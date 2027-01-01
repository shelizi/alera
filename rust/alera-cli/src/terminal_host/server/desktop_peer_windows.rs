//! Reads the process behind a loopback connection from Windows.

#![cfg(windows)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::net::SocketAddr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;

use windows::core::PWSTR;
use windows::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_FILES, FILETIME, HANDLE,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
    TCP_TABLE_OWNER_PID_CONNECTIONS,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::desktop_peer::{is_desktop_app, Processes, Seen};
use crate::terminal_host::process_group;

const AF_INET: u32 = 2;

struct Windows {
    /// Parent and program name of every process.
    listed: HashMap<u32, (u32, String)>,
    /// Open handles, so that no number is given away while it is asked about.
    held: Vec<OwnedHandle>,
}

pub(super) fn check(local: SocketAddr, peer: SocketAddr) -> Result<bool, String> {
    let pid = owner(local, peer)?;
    let mut processes = Windows {
        listed: list().map_err(|error| error.to_string())?,
        held: Vec::new(),
    };
    let desktop = is_desktop_app(&mut processes, pid)?;
    // Still the same owner, with its handle held.
    Ok(desktop && owner(local, peer)? == pid)
}

/// The process at the other end of the connection the Host accepted.
fn owner(local: SocketAddr, peer: SocketAddr) -> Result<u32, String> {
    let mut size = 0_u32;
    let mut buffer: Vec<u32> = Vec::new();
    for _ in 0..4 {
        let data = (!buffer.is_empty()).then(|| buffer.as_mut_ptr().cast::<c_void>());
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
            buffer = vec![0; (size as usize).div_ceil(size_of::<u32>())];
            continue;
        }
        if result != 0 || buffer.is_empty() {
            return Err(format!("the connection table cannot be read ({result})"));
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
            .find(|row| {
                port(row.dwLocalPort) == peer.port() && port(row.dwRemotePort) == local.port()
            })
            .map(|row| row.dwOwningPid)
            .ok_or_else(|| "the connection is not in the table".to_owned());
    }
    Err("the connection table keeps growing".to_owned())
}

fn list() -> windows::core::Result<HashMap<u32, (u32, String)>> {
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?;
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let snapshot = HANDLE(snapshot.as_raw_handle());
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe { Process32FirstW(snapshot, &mut entry) }?;
    let mut listed = HashMap::new();
    loop {
        let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase();
        listed.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
        match unsafe { Process32NextW(snapshot, &mut entry) } {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => return Ok(listed),
            Err(error) => return Err(error),
        }
    }
}

impl Processes for Windows {
    fn process(&mut self, pid: u32) -> Result<Option<Seen>, String> {
        let Some((parent, name)) = self.listed.get(&pid).cloned() else {
            return Ok(None);
        };
        let failed = |error: windows::core::Error| format!("process {pid}: {error}");
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
            .map_err(failed)?;
        let held = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        let handle = HANDLE(held.as_raw_handle());
        self.held.push(held);
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        unsafe { GetProcessTimes(handle, created, exited, kernel, user) }.map_err(failed)?;
        let created =
            (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
        let mut wide = vec![0_u16; 32_768];
        let mut length = wide.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(wide.as_mut_ptr()),
                &mut length,
            )
        }
        .map_err(failed)?;
        let image = PathBuf::from(String::from_utf16_lossy(&wide[..length as usize]));
        let flutter = image.with_file_name("flutter_windows.dll").is_file();
        let mut grouped = false;
        for (&owner, (_, program)) in &self.listed {
            let alera = owner == std::process::id()
                || matches!(program.as_str(), "alera.exe" | "alera-dev.exe");
            if alera && process_group::holds(owner, handle).map_err(failed)? {
                grouped = true;
                break;
            }
        }
        Ok(Some(Seen {
            parent,
            name,
            created,
            flutter,
            grouped,
        }))
    }
}
