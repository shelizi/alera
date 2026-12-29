use super::*;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

const LEFT_BEHIND: &str = "left behind:";

/// The programs named `alera.exe` that this one started.
fn alera_children(parent: u32) -> Vec<u32> {
    let mut children = Vec::new();
    // Safe: the entry has the size it says, and the handle is closed once.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
        while found {
            let name = String::from_utf16_lossy(&entry.szExeFile);
            if entry.th32ParentProcessID == parent
                && name
                    .trim_end_matches('\0')
                    .eq_ignore_ascii_case("alera.exe")
            {
                children.push(entry.th32ProcessID);
            }
            found = Process32NextW(snapshot, &mut entry).is_ok();
        }
        CloseHandle(snapshot).unwrap();
    }
    children
}

/// Run by the test below, in a test process that ends right after it.
#[test]
#[ignore = "started by programs_of_a_test_end_with_its_process"]
fn a_killed_host_leaves_its_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let control_path = dir.path().join("runtime-host.json");
    let (guard, port) = spawn_host(dir.path(), &control_path, "test-token");
    let host = guard.0.id();
    let (mut writer, mut reader) = connect(port);
    handshake(&mut writer, &mut reader, "test-token");
    send(
        &mut writer,
        json!({
            "id": 1,
            "type": "createOrAttach",
            "payload": {
                "sessionId": "left-session",
                "workspaceId": "left-workspace",
                "tabId": "left-tab",
                "workingDirectory": terminal_host_test_platform::working_directory(),
                "launch": terminal_host_test_platform::interactive_launch(),
                "cols": 80,
                "rows": 24
            }
        }),
    );
    let response = read_response(&mut reader, 1);
    assert_eq!(response["ok"], json!(true), "{response}");

    drop(guard);
    let left = alera_children(host);
    assert!(!left.is_empty(), "the Terminal ended with its Host");
    println!("\n{LEFT_BEHIND}{host}");
}

#[test]
fn programs_of_a_test_end_with_its_process() {
    let output = alera_core::child_process::windowless_command(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "leftover_programs_windows::a_killed_host_leaves_its_terminal",
            "--nocapture",
        ])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{said}");
    let host: u32 = said
        .lines()
        .find_map(|line| line.strip_prefix(LEFT_BEHIND))
        .expect("the other test did not run")
        .trim()
        .parse()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    while !alera_children(host).is_empty() {
        assert!(Instant::now() < deadline, "the Terminal is still there");
        std::thread::sleep(Duration::from_millis(50));
    }
}
