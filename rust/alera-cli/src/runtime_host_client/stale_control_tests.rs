//! A Host that was killed, or a computer that was turned off, leaves its
//! control file behind. Nothing listens on that port any more.
use super::*;
use crate::terminal_host::runtime_owner::RuntimeOwnerGuard;
use std::net::TcpListener;

fn closed_port() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.local_addr().unwrap().port()
}

fn publish(dir: &Path, name: &str, pid: u32, port: u16) {
    let control = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "pid": pid,
        "port": port,
        "token": "token",
        "runtimeCapabilities": [
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        ],
    });
    std::fs::write(dir.join(name), control.to_string()).unwrap();
}

/// Of a program that ran and ended just now.
fn dead_pid() -> u32 {
    let program = std::env::current_exe().unwrap();
    let mut child = alera_core::child_process::windowless_command(program)
        .arg("--list")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.wait().unwrap();
    child.id()
}

async fn failure(dir: &Path) -> HostConnectFailure {
    match RuntimeHostRpcClient::connect_classified(dir, None, false).await {
        Ok(_) => panic!("nobody answers"),
        Err(failure) => failure,
    }
}

/// Accepts connections like a Host whose server is busy: without an answer.
fn silent_listener() -> (TcpListener, u16) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

async fn silent(dir: &Path, pid: u32, port: u16) -> HostConnectFailure {
    let control = RuntimeHostControl {
        protocol_version: PROTOCOL_VERSION,
        pid: Some(pid),
        port,
        token: "token".into(),
        runtime_capabilities: Vec::new(),
    };
    let short = Duration::from_millis(200);
    match RuntimeHostRpcClient::connect_control_classified_with_timeouts(
        dir, &control, false, short, short,
    )
    .await
    {
        Ok(_) => panic!("nobody answers"),
        Err(failure) => failure,
    }
}

#[tokio::test]
async fn files_of_dead_hosts_do_not_look_like_a_busy_one() {
    let dir = tempfile::tempdir().unwrap();
    publish(dir.path(), CONTROL_FILE_NAME, dead_pid(), closed_port());
    publish(
        dir.path(),
        RUNTIME_CONTROL_FILE_NAME,
        dead_pid(),
        closed_port(),
    );
    assert_eq!(failure(dir.path()).await, HostConnectFailure::NotRunning);
    assert!(RuntimeHostRpcClient::connect(dir.path())
        .await
        .unwrap()
        .is_none());
    // Reading a status never removes anything.
    assert!(dir.path().join(CONTROL_FILE_NAME).exists());
}

#[tokio::test]
async fn a_number_that_another_program_got_does_not_keep_a_dead_host_alive() {
    let dir = tempfile::tempdir().unwrap();
    // This test holds the lock as the owner, then ends without cleaning up.
    drop(RuntimeOwnerGuard::acquire(dir.path()).unwrap());
    let owner = dir.path().join("runtime-owner.json");
    let mut record: Value = serde_json::from_slice(&std::fs::read(&owner).unwrap()).unwrap();
    record["processStartMarker"] = json!(1);
    std::fs::write(&owner, record.to_string()).unwrap();
    let (_listener, port) = silent_listener();
    assert_eq!(
        silent(dir.path(), std::process::id(), port).await,
        HostConnectFailure::NotRunning
    );
}

#[tokio::test]
async fn a_live_owner_that_does_not_answer_stays_busy() {
    let dir = tempfile::tempdir().unwrap();
    let _owner = RuntimeOwnerGuard::acquire(dir.path()).unwrap();
    let (_listener, port) = silent_listener();
    assert!(silent(dir.path(), std::process::id(), port).await.is_busy());
}

#[tokio::test]
async fn a_dead_file_does_not_hide_the_host_behind_it() {
    let dir = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let (read_half, mut write_half) = socket.into_split();
        BufReader::new(read_half).lines().next_line().await.unwrap();
        write_half
            .write_all(b"{\"id\":1,\"ok\":true,\"payload\":{}}\n")
            .await
            .unwrap();
    });
    publish(dir.path(), CONTROL_FILE_NAME, dead_pid(), closed_port());
    publish(
        dir.path(),
        RUNTIME_CONTROL_FILE_NAME,
        std::process::id(),
        port,
    );
    assert!(RuntimeHostRpcClient::connect(dir.path())
        .await
        .unwrap()
        .is_some());
    server.await.unwrap();
}
