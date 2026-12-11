//! Opt-in desktop history acceptance through the actual private Host,
//! authenticated native CLI bridge, SQLite store and hidden GPUI window.
use super::*;
use alera_core::{
    management_acp::ManagementProvider,
    runtime::{ManagementStoredEvent, RuntimeStore},
};

const SESSION: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const GENERATION: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const OTHER_SESSION: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

async fn seed(root: &Path) {
    let store = RuntimeStore::open(root).await.unwrap();
    for (session, generation, count) in [
        (SESSION, GENERATION, 160),
        (OTHER_SESSION, "dddddddd-dddd-4ddd-8ddd-dddddddddddd", 3),
    ] {
        store
            .create_management_session(
                session,
                ManagementProvider::Claude,
                "Isolated history fixture",
                false,
            )
            .await
            .unwrap();
        store
            .begin_management_native_open(session, generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(session, generation, session, true)
            .await
            .unwrap();
        for first in (1..=count).step_by(64) {
            let events = (first..=(first + 63).min(count))
                .map(|cursor| ManagementStoredEvent {
                    cursor,
                    event: json!({"kind":"userPrompt","text":format!("Fixture {cursor} {}",
                    "variable-height text ".repeat((cursor % 5 + 1) as usize))}),
                })
                .collect::<Vec<_>>();
            store
                .append_management_history(session, generation, &events)
                .await
                .unwrap();
        }
    }
}

#[test]
#[ignore = "real isolated Windows Host + GPUI test; requires isolated-host-conformance"]
fn gpui_management_history_real_host() {
    let native = std::path::PathBuf::from(
        std::env::var_os("ALERA_GPUI_MANAGEMENT_TEST")
            .expect("ALERA_GPUI_MANAGEMENT_TEST must point to the native test executable"),
    );
    assert!(native.is_file(), "GPUI test executable is missing");
    let sandbox = tempfile::tempdir().unwrap();
    let root = sandbox.path();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(seed(root));
    let token = uuid::Uuid::new_v4().to_string();
    let (_host, port) = isolated_host(root, &token, false);
    assert!(
        records(root)
            .iter()
            .any(|r| r["msg"] == "isolated host skipped global integration writes"),
        "private Host did not confirm integration isolation"
    );
    std::fs::write(
        root.join("management-history-fixture.marker"),
        "isolated-host-conformance",
    )
    .unwrap();
    let mut control = Client::new(port, &token);
    let home = root.join("agent-integration-home");
    // The GPUI child inherits these private paths when it starts the real
    // native-management-bridge. No real Agent or desktop app is opened.
    let child = alera_core::child_process::windowless_command(native)
        .args([
            "native_management_agent_ui::smoke::native_management_older_history_real_host",
            "--ignored",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("ALERA_MANAGEMENT_TEST_RUNTIME", root)
        .env("ALERA_MANAGEMENT_TEST_CLI", env!("CARGO_BIN_EXE_alera"))
        .env("ALERA_TEST_ISOLATED_HOST", "1")
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", home.join("AppData/Roaming"))
        .env("LOCALAPPDATA", home.join("AppData/Local"))
        .env("XDG_CONFIG_HOME", home.join("AppData/Roaming"))
        .env("ALERA_CLOUD_URL", "http://127.0.0.1:9")
        .spawn()
        .expect("start hidden native history test");
    let mut child = HostGuard(child);
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "private GPUI history acceptance timed out"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    control.call("host.shutdown", json!({"force":true}));
    assert!(status.success(), "private GPUI history test failed");
    println!("REAL_MANAGEMENT_HISTORY_PASS: private SQLite, Host, CLI bridge and GPUI");
}
