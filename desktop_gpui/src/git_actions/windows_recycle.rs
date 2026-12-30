//! Windows Shell recycle-only request, with a progress sink that refuses
//! non-recycling delete callbacks and verifies the actual recycled item.
use std::{path::Path, sync::{Arc, atomic::{AtomicBool, Ordering}}};
use std::os::windows::ffi::OsStrExt;
use windows::core::{implement, Error, HRESULT, PCWSTR, Ref, Result as WinResult};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE, FOFX_EARLYFAILURE,
    FOFX_ADDUNDORECORD, FOF_NOERRORUI, FOF_NO_CONNECTED_ELEMENTS, FOF_NORECURSION,
    FOF_WANTNUKEWARNING, FOF_SILENT, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

fn refuse() -> WinResult<()> { Err(Error::from_hresult(E_ABORT)) }

#[implement(IFileOperationProgressSink)]
struct RecycleSink { confirmed: Arc<AtomicBool> }

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for RecycleSink_Impl {
    fn StartOperations(&self) -> WinResult<()> { Ok(()) }
    fn FinishOperations(&self, result: HRESULT) -> WinResult<()> { result.ok() }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { refuse() }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { refuse() }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { refuse() }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { refuse() }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { refuse() }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { refuse() }
    fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> WinResult<()> {
        if item.is_null() || flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 { return refuse(); }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, result: HRESULT, recycled: Ref<IShellItem>) -> WinResult<()> {
        result.ok()?;
        // A successful HRESULT alone is insufficient: Microsoft documents
        // a null newly-created item when the file was fully deleted.
        if recycled.is_null() { return refuse(); }
        self.confirmed.store(true, Ordering::Release);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { refuse() }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { refuse() }
    fn UpdateProgress(&self, _: u32, _: u32) -> WinResult<()> { Ok(()) }
    fn ResetTimer(&self) -> WinResult<()> { Ok(()) }
    fn PauseTimer(&self) -> WinResult<()> { Ok(()) }
    fn ResumeTimer(&self) -> WinResult<()> { Ok(()) }
}

struct ComApartment;
impl Drop for ComApartment {
    fn drop(&mut self) { unsafe { CoUninitialize(); } }
}

fn recycle_on_sta(path: &Path, allow_folder: bool) -> Result<(), String> {
    let kind = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?.file_type();
    // A link is moved as itself: without recursion its target stays untouched.
    if !kind.is_file() && !kind.is_symlink() && !(allow_folder && kind.is_dir()) {
        return Err("Recycle target is no longer a regular file".into());
    }
    let mut name: Vec<u16> = path.as_os_str().encode_wide().collect();
    if name.contains(&0) { return Err("Invalid recycle path".into()); }
    name.push(0);
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| e.to_string())?;
        let _apartment = ComApartment;
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        // Request the Recycle Bin, never Yes-to-All or permanent deletion.
        // Early failure means the caller can stop the remainder of the batch.
        let folder_scope = if kind.is_dir() { Default::default() } else { FOF_NORECURSION };
        op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOFX_EARLYFAILURE
            | FOF_NOERRORUI | FOF_NO_CONNECTED_ELEMENTS | folder_scope | FOF_WANTNUKEWARNING | FOF_SILENT)
            .map_err(|e| e.to_string())?;
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).map_err(|e| e.to_string())?;
        let confirmed = Arc::new(AtomicBool::new(false));
        let sink: IFileOperationProgressSink = RecycleSink { confirmed: confirmed.clone() }.into();
        op.DeleteItem(&item, &sink).map_err(|e| e.to_string())?;
        op.PerformOperations().map_err(|e| format!("Windows Recycle Bin operation failed or was refused: {e}"))?;
        if op.GetAnyOperationsAborted().map_err(|e| e.to_string())?.as_bool()
            || !confirmed.load(Ordering::Acquire) {
            return Err("Windows did not confirm a recycled item; inspect the file and Recycle Bin before retrying".into());
        }
    }
    Ok(())
}

pub(super) fn recycle(path: &Path, allow_folder: bool) -> Result<(), String> {
    // The GPUI background executor may already have an incompatible COM
    // apartment. Own the STA on a short-lived worker and never change it.
    std::thread::scope(|scope| scope.spawn(|| recycle_on_sta(path, allow_folder)).join())
        .map_err(|_| "Windows recycle worker panicked".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    // Opt-in actual Shell acceptance. Only one uniquely owned synthetic
    // temporary file is ever sent to the Recycle Bin.
    #[test]
    #[ignore = "requires an interactive Windows Shell with Recycle Bin enabled"]
    fn actual_windows_recycle_owned_fixture() {
        let dir = tempfile::Builder::new().prefix("alera-recycle-fixture-").tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = root.join("synthetic-recycle-test.txt");
        std::fs::write(&path, b"Alera synthetic recycle acceptance fixture").unwrap();
        recycle(&path, false).expect("Windows must confirm the recycled fixture");
        assert!(!path.exists(), "Confirmed recycled fixture still exists");
    }

    #[test]
    #[ignore = "requires an interactive Windows Shell with Recycle Bin enabled"]
    fn actual_windows_recycle_of_a_junction_keeps_its_target() {
        let dir = tempfile::Builder::new().prefix("alera-recycle-fixture-").tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let (target, link) = (root.join("target"), root.join("synthetic-recycle-link"));
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("keep.txt"), b"keep").unwrap();
        // Junctions need no privilege, unlike symbolic links.
        assert!(
            alera_core::child_process::windowless_command("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&link)
                .arg(&target)
                .output()
                .unwrap()
                .status
                .success()
        );
        recycle(&link, false).expect("Windows must confirm the recycled link");
        assert!(std::fs::symlink_metadata(&link).is_err());
        assert_eq!(std::fs::read(target.join("keep.txt")).unwrap(), b"keep");
    }

    #[test]
    fn recycle_sink_refuses_non_recycle_flags_and_unconfirmed_completion() {
        let confirmed = Arc::new(AtomicBool::new(false));
        let sink: IFileOperationProgressSink = RecycleSink { confirmed: confirmed.clone() }.into();
        unsafe {
            assert!(sink.PreDeleteItem(0, None::<&IShellItem>).is_err());
            assert!(sink.PostDeleteItem(TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32,
                None::<&IShellItem>, HRESULT(0), None::<&IShellItem>).is_err());
        }
        assert!(!confirmed.load(Ordering::Acquire));
    }
}
