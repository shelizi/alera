use super::*;
use serde_json::json;

#[test]
fn renders_offline_charts_and_unknown_states_without_injected_text() {
    let history = json!({"state":"stale","alerts":[{"rule":"<script>bad</script>","state":"<script>bad</script>","threshold":10}],
    "samples":[
        {"observedAt":100,"continuous":false,"runtimes":1,"socketPercent":20,"interval":null},
        {"observedAt":160,"continuous":true,"runtimes":2,"socketPercent":40,"interval":{"receivedBytesPerSecond":1024}},
        {"observedAt":340,"continuous":false,"runtimes":3,"socketPercent":60,"interval":null}
    ]});
    let html = render(
        DatabaseDriver::Sqlite,
        &Observation {
            now: 341,
            live: json!({"state":"stale","liveWebSocketCount":null}),
            history,
            resources: json!({"state":"unavailable"}),
            backups: json!({"state":"disabled"}),
        },
    );
    assert!(html.contains("Stale / historical only"));
    assert!(html.contains("Unknown rule"));
    assert!(html.contains("Content-Security-Policy"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(html.contains("M72.00,106.67 L224.50,63.33 M682.00,20.00"));
    assert!(html.contains("Relay traffic"));
    assert!(html.contains("Process CPU history"));
    assert!(html.contains("No observations for this metric."));
}

#[test]
fn resource_charts_break_at_unknown_values_and_restarts() {
    let samples = json!([
        {"observedAt":100,"continuous":false,"resources":{"cpuPercent":100}},
        {"observedAt":160,"continuous":true,"resources":null},
        {"observedAt":220,"continuous":true,"resources":{"cpuPercent":200}},
        {"observedAt":280,"continuous":false,"resources":{"cpuPercent":50}}
    ]);
    let mut html = String::new();
    chart(
        &mut html,
        "CPU",
        "%",
        samples.as_array().unwrap(),
        &[Series {
            label: "CPU",
            class: "a",
            key: "resources.cpuPercent",
            interval: false,
            divisor: 1.0,
        }],
        None,
    );
    assert!(html.contains("M72.00,85.00 M478.67,20.00 M682.00,117.50"));
    assert!(!html.contains("L478.67"));
}

#[test]
fn export_refuses_existing_file_and_non_html_destination() {
    let root = crate::private::test_directory::private_tempdir();
    let target = root.path().join("report.html");
    write_new(&target, "<html>first</html>").unwrap();
    assert!(write_new(&target, "<html>second</html>").is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "<html>first</html>");
    assert!(write_new(&root.path().join("report.json"), "bad").is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o077,
            0
        );
        std::os::unix::fs::symlink(&target, root.path().join("link.html")).unwrap();
        assert!(write_new(&root.path().join("link.html"), "bad").is_err());
    }
}
