//! Read-only synthetic history CLI subprocess acceptance. No real Host,
//! provider files, Agent processes or hooks are used.
use alera_gpui_desktop::runtime_bridge::RuntimeCliBridge;
use serde_json::{json, Value};
use std::{io, path::Path};

const WS: &str = "history-smoke-workspace";
const TAB: &str = "history-smoke-tab";
const MARKER: &str = "agent-history-smoke-only";

fn child(args: &[String]) -> io::Result<()> {
    if !matches!(args.len(), 13 | 15)
        || args[..4] != ["terminal", "--no-start", "--json", "--runtime-dir"]
        || args[5..12] != ["history-messages", "--workspace-id", WS, "--tab-id", TAB, "--max-messages", "30"]
        || args[12] != "--confirm-read"
        || !Path::new(&args[4]).join(MARKER).is_file()
    {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "invalid fixture invocation"));
    }
    let end = if args.len() == 13 {
        90
    } else {
        if args[13] != "--before" {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "missing cursor"));
        }
        match args[14].as_str() {
            "60" => 60,
            "30" => 30,
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid fixture cursor")),
        }
    };
    let start = end - 30;
    let rows: Vec<Value> = (start..end).map(|n| {
        let text = format!("{n:03}:") + &"\u{6f22}".repeat(7_996);
        json!({"role": if n % 2 == 0 {"user"} else {"assistant"}, "text": text})
    }).collect();
    println!("{}", json!({"source":"nativeProvider","readOnly":true,
        "messages":rows,"hasMore":start>0,
        "nextBefore":if start>0 {Some(start)} else {None}}));
    Ok(())
}

fn smoke() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    std::fs::write(temp.path().join(MARKER), b"fixture only")?;
    std::fs::write(temp.path().join("host.json"), b"{}")?;
    let bridge = RuntimeCliBridge::new(std::env::current_exe()?, temp.path());
    let mut cursor = None;
    let mut all: Vec<usize> = Vec::new();
    for page_index in 0..3 {
        let page = bridge.read_resumed_agent_messages(WS, TAB, cursor)?;
        assert_eq!(page["source"], "nativeProvider");
        assert_eq!(page["readOnly"], true);
        let rows = page["messages"].as_array().expect("fixture messages");
        assert_eq!(rows.len(), 30);
        let bytes = serde_json::to_vec(&page)?.len();
        assert!(bytes > 512 * 1024 && bytes < 2 * 1024 * 1024);
        let mut received = Vec::new();
        for row in rows {
            let text = row["text"].as_str().expect("fixture text");
            assert_eq!(text.chars().count(), 8_000);
            let n: usize = text[..3].parse()?;
            assert_eq!(row["role"], if n % 2 == 0 {"user"} else {"assistant"});
            received.push(n);
        }
        all.splice(0..0, received);
        let next = page["nextBefore"].as_u64();
        assert_eq!(page["hasMore"].as_bool(), Some(next.is_some()));
        assert!(next.is_none_or(|n| n > 0 && cursor.is_none_or(|old| n < old)));
        cursor = next;
        println!("HISTORY_BRIDGE_PASS page={} messages={} bytes={} has_more={}",
            page_index+1, rows.len(), bytes, cursor.is_some());
    }
    assert_eq!(cursor, None);
    assert_eq!(all, (0..90).collect::<Vec<_>>());
    assert!(bridge.read_resumed_agent_messages(WS, TAB, Some(1)).is_err());
    assert!(!temp.path().join("runtime-host.json").exists());
    println!("HISTORY_BRIDGE_PASS 90 messages in chronological order; no gaps or duplicates");
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result: Result<(), Box<dyn std::error::Error>> = if args.is_empty() {
        smoke()
    } else {
        child(&args).map_err(Into::into)
    };
    if let Err(error) = result {
        eprintln!("HISTORY_BRIDGE_FAIL {error}");
        std::process::exit(1);
    }
}
