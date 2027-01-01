//! Holds a command and everything it starts, so that all of it ends together,
//! and tells whether a connection to the Host comes from inside one.

use std::io;

use tokio::net::TcpStream;
use tokio::process::Child;

use super::running::running_containments;

#[cfg(windows)]
pub(super) struct Contained(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Contained {
    fn handle(&self) -> windows::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        windows::Win32::Foundation::HANDLE(self.0.as_raw_handle())
    }

    pub(super) fn kill(&self) {
        use windows::Win32::System::JobObjects::TerminateJobObject;
        if let Err(error) = unsafe { TerminateJobObject(self.handle(), 1) } {
            tracing::warn!("a command of an external agent did not end: {error}");
        }
    }

    fn holds(&self, process: windows::Win32::Foundation::HANDLE) -> bool {
        use windows::Win32::System::JobObjects::IsProcessInJob;
        let mut inside = windows::core::BOOL::default();
        let asked = unsafe { IsProcessInJob(process, Some(self.handle()), &mut inside) };
        asked.is_err() || inside.as_bool()
    }
}

/// The job ends its processes also when the Host ends. It allows no process to
/// leave it.
#[cfg(windows)]
pub(super) fn contain(child: &Child) -> io::Result<Contained> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    let process = child
        .raw_handle()
        .ok_or_else(|| io::Error::other("the command already ended"))?;
    let raw = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(io::Error::other)?;
    let job = Contained(unsafe { OwnedHandle::from_raw_handle(raw.0) });
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            job.handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(io::Error::other)?;
    unsafe { AssignProcessToJobObject(job.handle(), HANDLE(process)) }.map_err(io::Error::other)?;
    Ok(job)
}

#[cfg(not(windows))]
pub(super) struct Contained(i32);

#[cfg(not(windows))]
impl Contained {
    pub(super) fn kill(&self) {
        // Safe: only a signal to the group the command was started in.
        unsafe {
            libc::kill(-self.0, libc::SIGKILL);
        }
    }
}

#[cfg(not(windows))]
pub(super) fn contain(child: &Child) -> io::Result<Contained> {
    child
        .id()
        .and_then(|id| i32::try_from(id).ok())
        .map(Contained)
        .ok_or_else(|| io::Error::other("the command already ended"))
}

/// A command must not drive Alera: it could read the token of the Host. Only
/// Windows can tell who connected; a process that a system service started for
/// a command is outside its job and is not recognized.
pub(in crate::terminal_host) fn from_running_command(stream: &TcpStream) -> bool {
    let running = running_containments();
    if running.is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        let (Ok(local), Ok(peer)) = (stream.local_addr(), stream.peer_addr()) else {
            return true;
        };
        match owner(local.port(), peer.port()) {
            // Refused when it cannot be told; the apps connect again.
            None => true,
            Some(pid) => in_one_of(&running, pid),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = stream;
        false
    }
}

#[cfg(windows)]
fn in_one_of(running: &[std::sync::Arc<Contained>], pid: u32) -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // A process of the user that cannot be opened is none of the commands,
    // which run as the user.
    let Ok(raw) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let held = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let process = HANDLE(held.as_raw_handle());
    running.iter().any(|job| job.holds(process))
}

/// The process at the other end of a loopback connection.
#[cfg(windows)]
fn owner(local_port: u16, peer_port: u16) -> Option<u32> {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        TCP_TABLE_OWNER_PID_CONNECTIONS,
    };
    const AF_INET: u32 = 2;
    let mut size = 0_u32;
    let mut buffer: Vec<u32> = Vec::new();
    for _ in 0..4 {
        let data = (!buffer.is_empty()).then(|| buffer.as_mut_ptr().cast());
        let result = unsafe {
            GetExtendedTcpTable(
                data,
                &mut size,
                false,
                AF_INET,
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER.0 {
            size += 4096;
            buffer = vec![0; (size as usize).div_ceil(4)];
            continue;
        }
        if result != 0 || buffer.is_empty() {
            return None;
        }
        let table = buffer.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
        // Safe: Windows filled the buffer with this many rows.
        let rows: &[MIB_TCPROW_OWNER_PID] = unsafe {
            std::slice::from_raw_parts(
                std::ptr::addr_of!((*table).table).cast(),
                (*table).dwNumEntries as usize,
            )
        };
        // The port is in network order in the low half.
        let port = |value: u32| u16::from_be(value as u16);
        return rows
            .iter()
            .find(|row| port(row.dwLocalPort) == peer_port && port(row.dwRemotePort) == local_port)
            .map(|row| row.dwOwningPid);
    }
    None
}
