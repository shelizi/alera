//! Real ConPTY input/output while an isolated Host removes a large checkout.
use super::*;
use std::fs;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

/// Retain handles only for the private test Host's verified Workers.
struct FixtureWorker(OwnedHandle);

impl FixtureWorker {
    fn capture(root: &Path, session: &str, workspace: &str, host_pid: u32) -> Self {
        use sha2::{Digest, Sha256};
        let manifest = root.join("pty-workers").join(format!("{}.json", hex::encode(Sha256::digest(session.as_bytes()))));
        let record: Value = serde_json::from_slice(&fs::read(manifest).expect("private Worker manifest")).unwrap();
        assert_eq!(record["sessionId"], session);
        assert_eq!(record["workspaceId"], workspace);
        let pid = record["workerPid"].as_u64().unwrap() as u32;
        assert_ne!(pid, host_pid);
        let worker_pid = sysinfo::Pid::from_u32(pid);
        let mut system = sysinfo::System::new();
        let expected_start = record["workerStartTime"].as_u64().unwrap();
        let mut verify = || {
            system.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&[worker_pid]), true, sysinfo::ProcessRefreshKind::nothing());
            let process = system.process(worker_pid).expect("private Worker alive");
            assert_eq!(process.parent().map(|parent| parent.as_u32()), Some(host_pid));
            assert_eq!(process.start_time(), expected_start);
        };
        verify();
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) }.expect("retain private Worker handle");
        let owned = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        verify();
        Self(owned)
    }

    fn alive(&self) -> bool {
        (unsafe { WaitForSingleObject(HANDLE(self.0.as_raw_handle()), 0) }) == WAIT_TIMEOUT
    }

    fn wait_stopped(&self) {
        assert_eq!(unsafe { WaitForSingleObject(HANDLE(self.0.as_raw_handle()), 10_000) }, WAIT_OBJECT_0, "private Worker did not exit");
    }
}

impl Drop for FixtureWorker {
    fn drop(&mut self) {
        if self.alive() {
            let handle = HANDLE(self.0.as_raw_handle());
            let _ = unsafe { TerminateProcess(handle, 1) };
            let _ = unsafe { WaitForSingleObject(handle, 5_000) };
        }
    }
}

struct PrivateWorktreeHost {
    host: HostGuard,
    port: u16,
    token: String,
    workers: Vec<FixtureWorker>,
}

impl PrivateWorktreeHost {
    fn shutdown(&mut self) -> bool {
        if self.host.0.try_wait().ok().flatten().is_some() { return true; }
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_secs(2)) else { return false; };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let Ok(copy) = stream.try_clone() else { return false; };
        let mut reader = BufReader::new(copy);
        let hello = json!({"id": 0, "type": "hello", "payload": {"protocolVersion": PROTOCOL_VERSION, "token": self.token}});
        if writeln!(stream, "{hello}").is_err() { return false; }
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || !serde_json::from_str::<Value>(&line).is_ok_and(|v| v["ok"] == true) { return false; }
        if writeln!(stream, "{}", json!({"id": 1, "type": "host.shutdown", "payload": {"force": true}})).is_err() { return false; }
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if self.host.0.try_wait().ok().flatten().is_some() { return true; }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }
}

impl Drop for PrivateWorktreeHost {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

fn seed_checkout_repository(root: &Path) -> std::path::PathBuf {
    let path = root.join("repo");
    let repo = git2::Repository::init(&path).unwrap();
    fs::write(path.join(".gitignore"), "build/\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(".gitignore")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("Test", "test@example.com").unwrap();
    repo.commit(Some("refs/heads/main"), &signature, &signature, "initial", &tree, &[]).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    path
}

fn launch_terminal(client: &mut Client, workspace: &str, path: &str, session: &str, launch: Value) -> Value {
    let tab = format!("tab-{session}");
    let now = chrono::Utc::now().to_rfc3339();
    client.call("tab.upsert", json!({
        "id": tab, "workspaceId": workspace, "kind": "terminal",
        "title": session, "createdAt": now, "updatedAt": now,
        "payload": {"terminalSessionId": session}
    }));
    let attachment = client.call("createOrAttach", json!({
        "sessionId": session, "workspaceId": workspace, "tabId": tab,
        "workingDirectory": path, "viewLeaseId": format!("lease-{session}"),
        "launch": launch, "cols": 80, "rows": 24
    }));
    assert_eq!(attachment["running"], true, "{attachment}");
    attachment
}

fn send_request(client: &mut Client, kind: &str, payload: Value) -> i64 {
    client.id += 1;
    send(&mut client.writer, json!({"id": client.id, "type": kind, "payload": payload}));
    client.id
}

#[test]
fn native_worktree_removal_preserves_unrelated_conpty_input_output_and_resize() {
    run_removal_isolation(false);
}

#[test]
fn native_worktree_removal_preserves_unrelated_worker_process() {
    run_removal_isolation(true);
}

fn run_removal_isolation(worker_mode: bool) {
    let root = tempfile::tempdir().unwrap();
    let repo = seed_checkout_repository(root.path());
    let worktrees = root.path().join("worktrees");
    fs::create_dir(&worktrees).unwrap();
    // Seed only this disposable RuntimeStore, never the user's live Host.
    {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let store = alera_core::runtime::RuntimeStore::open(root.path()).await.unwrap();
            store.set_workspace_directory(Some(worktrees.to_str().unwrap())).await.unwrap();
        });
    }
    let token = "isolated-worktree-removal-test";
    let (host, port) = isolated_host_with_worker_mode(root.path(), token, true, worker_mode);
    let mut guard = PrivateWorktreeHost { host, port, token: token.to_string(), workers: Vec::new() };
    let mut client = Client::new(port, token);
    let now = chrono::Utc::now().to_rfc3339();
    client.call("project.upsert", json!({
        "id": "native-removal-project", "name": "Native removal test",
        "repoPath": repo, "kind": "gitRepository",
        "createdAt": now, "updatedAt": now
    }));
    let mut paths = Vec::new();
    for (id, branch) in [("delete-workspace", "feature/delete"), ("keep-workspace", "feature/keep")] {
        let result = client.call("workspace.createManaged", json!({
            "id": id, "projectId": "native-removal-project",
            "branch": branch, "sourceBranch": "main", "skipSetup": true
        }));
        paths.push(result["workspace"]["path"].as_str().expect("created checkout path").to_owned());
    }
    // Real filesystem work, but only ignored disposable build artifacts.
    const FILES: usize = 20_000;
    let build = Path::new(&paths[0]).join("build");
    for folder in 0..(FILES / 100) {
        let directory = build.join(format!("chunk-{folder:03}"));
        fs::create_dir_all(&directory).unwrap();
        for file in 0..100 {
            fs::write(directory.join(format!("file-{file:03}")), [0u8; 64]).unwrap();
        }
    }
    launch_terminal(&mut client, "delete-workspace", &paths[0], "delete-pty", terminal_host_test_platform::long_running_launch());
    if worker_mode {
        guard.workers.push(FixtureWorker::capture(root.path(), "delete-pty", "delete-workspace", guard.host.0.id()));
    }
    let mut launch = terminal_host_test_platform::input_echo_launch();
    launch["arguments"] = json!(["/d", "/v:on", "/s", "/c",
        "echo READY& set /p line=& echo GOT:!line!& set /p line=& echo GOT:!line!& exit /b 0"]);
    let attached = launch_terminal(&mut client, "keep-workspace", &paths[1], "keep-pty", launch);
    if worker_mode {
        guard.workers.push(FixtureWorker::capture(root.path(), "keep-pty", "keep-workspace", guard.host.0.id()));
    }
    let mut output = attached["snapshotBase64"].as_str()
        .and_then(|value| STANDARD.decode(value).ok()).unwrap_or_default();
    read_output_until(&mut client.reader, &mut output, "READY");
    output.clear();

    let started = Instant::now();
    let removal = send_request(&mut client, "workspace.removeManagedClean", json!({
        "id": "delete-workspace", "expectedCleanPath": paths[0], "closeSessions": true
    }));
    let write = send_request(&mut client, "terminal.writeObserved", json!({
        "sessionId": "keep-pty", "workspaceId": "keep-workspace", "tabId": "tab-keep-pty",
        "viewLeaseId": "lease-keep-pty", "dataBase64": STANDARD.encode(b"INFLIGHT\r")
    }));
    let resize = send_request(&mut client, "terminal.resizeObserved", json!({
        "sessionId": "keep-pty", "workspaceId": "keep-workspace", "tabId": "tab-keep-pty",
        "viewLeaseId": "lease-keep-pty", "cols": 100, "rows": 30
    }));
    let status = send_request(&mut client, "status.get", json!({}));
    let mut removed = false;
    let mut wrote = false;
    let mut resized = false;
    let mut status_ok = false;
    let mut output_during_removal = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut write_latency = None;
    let mut removal_latency = None;
    while !(removed && wrote && resized && status_ok && String::from_utf8_lossy(&output).contains("GOT:INFLIGHT")) {
        assert!(Instant::now() < deadline, "worktree concurrency request timed out");
        let message = read_message(&mut client.reader);
        if message["event"] == "exit" && message["payload"]["sessionId"] == "keep-pty" {
            panic!("unrelated PTY exited during deletion: {message}");
        }
        if message["payload"]["sessionId"] == "keep-pty"
            && collect_output(&message, &mut output)
            && !removed
            && String::from_utf8_lossy(&output).contains("GOT:INFLIGHT")
        {
            output_during_removal = true;
        }
        match message["id"].as_i64() {
            Some(id) if id == removal => {
                assert_eq!(message["ok"], true, "worktree removal failed: {message}");
                removed = true;
                removal_latency = Some(started.elapsed());
            }
            Some(id) if id == write => {
                assert_eq!(message["ok"], true, "unrelated PTY input failed: {message}");
                assert!(!removed, "input acknowledgement waited for Worktree removal");
                wrote = true;
                write_latency = Some(started.elapsed());
            }
            Some(id) if id == resize => {
                assert_eq!(message["ok"], true, "unrelated PTY resize failed: {message}");
                assert!(!removed, "resize waited for Worktree removal");
                resized = true;
            }
            Some(id) if id == status => {
                assert_eq!(message["ok"], true, "Host stopped responding: {message}");
                status_ok = true;
            }
            _ => {}
        }
    }
    assert!(output_during_removal, "real shell output did not overlap removal");
    assert!(!Path::new(&paths[0]).exists());
    assert!(Path::new(&paths[1]).is_dir());
    if worker_mode {
        assert!(!guard.workers[0].alive(), "deleted Worker still alive");
        assert!(guard.workers[1].alive(), "unrelated Worker stopped");
    }
    let observed = client.call("terminal.observeExisting", json!({
        "sessionId": "keep-pty", "workspaceId": "keep-workspace", "tabId": "tab-keep-pty",
        "viewLeaseId": "lease-keep-pty"
    }));
    assert_eq!(observed["running"], true);
    assert_eq!(observed["snapshotCols"], 100);
    assert_eq!(observed["snapshotRows"], 30);
    output.clear();
    let after = send_request(&mut client, "terminal.writeObserved", json!({
        "sessionId": "keep-pty", "workspaceId": "keep-workspace", "tabId": "tab-keep-pty",
        "viewLeaseId": "lease-keep-pty", "dataBase64": STANDARD.encode(b"AFTER\r")
    }));
    let mut ack = false;
    while !(ack && String::from_utf8_lossy(&output).contains("GOT:AFTER")) {
        let message = read_message(&mut client.reader);
        if message["id"] == after {
            assert_eq!(message["ok"], true, "{message}");
            ack = true;
        }
        if message["payload"]["sessionId"] == "keep-pty" {
            collect_output(&message, &mut output);
        }
    }
    drop(client);
    assert!(guard.shutdown(), "private Host did not shut down");
    for worker in &guard.workers { worker.wait_stopped(); }
    let repo = git2::Repository::open(repo).unwrap();
    assert!(repo.find_branch("feature/delete", git2::BranchType::Local).is_ok());
    eprintln!("native Worktree isolation: {FILES} files; input={:?}; removal={:?}; real output overlapped removal; survivor responded afterward", write_latency.unwrap(), removal_latency.unwrap());
}
