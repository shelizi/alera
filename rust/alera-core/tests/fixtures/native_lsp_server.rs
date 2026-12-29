//! Standalone deterministic stdio LSP fixture, compiled only by the
//! native_language_server tests. No network, real provider or project data.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::Duration;

fn receive(reader: &mut impl BufRead) -> String {
    let mut length = 0;
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length: ") {
            length = value.trim().parse::<usize>().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    String::from_utf8(body).unwrap()
}

fn send(body: &str) {
    let mut output = io::stdout().lock();
    write!(output, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
    output.flush().unwrap();
}

fn id(body: &str) -> &str {
    let value = body.split_once("\"id\":").unwrap().1;
    &value[..value
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(value.len())]
}

fn assert_method(body: &str, method: &str) {
    assert!(
        body.contains(&format!("\"method\":\"{method}\"")),
        "Unexpected method"
    );
}

/// The key order depends on the serde_json features of the whole build.
fn has_position(body: &str, name: &str, line: u32, character: u32) -> bool {
    body.contains(&format!(
        "\"{name}\":{{\"character\":{character},\"line\":{line}}}"
    )) || body.contains(&format!(
        "\"{name}\":{{\"line\":{line},\"character\":{character}}}"
    ))
}

fn uri(body: &str) -> &str {
    body.split_once("\"uri\":\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut reader = BufReader::new(io::stdin().lock());
    let initialize = receive(&mut reader);
    assert_method(&initialize, "initialize");
    assert!(initialize.contains("\"positionEncodings\":[\"utf-16\"]"));
    if mode == "hang-init" {
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    let response = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"capabilities\":{{\"positionEncoding\":\"utf-16\",\"textDocumentSync\":{{\"openClose\":true,\"change\":2}},\"definitionProvider\":true,\"implementationProvider\":true,\"referencesProvider\":true}}}}}}",
        id(&initialize)
    );
    let response = if mode == "full-sync" {
        response.replace(
            "\"textDocumentSync\":{\"openClose\":true,\"change\":2}",
            "\"textDocumentSync\":1",
        )
    } else {
        response
    };
    send(&response);
    assert_method(&receive(&mut reader), "initialized");
    let open = receive(&mut reader);
    assert_method(&open, "textDocument/didOpen");
    assert!(open.contains("\"version\":1"));
    assert!(open.contains("🦀foo\\r\\n"));
    let current_uri = uri(&open);
    let definition = receive(&mut reader);
    assert_method(&definition, "textDocument/definition");
    assert!(has_position(&definition, "position", 0, 2));
    if mode == "hang-query" {
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    // Interleaved server request must be rejected without touching disk.
    send(
        r#"{"jsonrpc":"2.0","id":"fixture-edit","method":"workspace/applyEdit","params":{"edit":{"changes":{}}}}"#,
    );
    let denied = receive(&mut reader);
    assert!(denied.contains("\"id\":\"fixture-edit\"") && denied.contains("\"applied\":false"));
    send(
        r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"fixture"}}"#,
    );
    send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":[{{\"targetUri\":\"{}\",\"targetRange\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":0,\"character\":5}}}},\"targetSelectionRange\":{{\"start\":{{\"line\":0,\"character\":2}},\"end\":{{\"line\":0,\"character\":5}}}}}}]}}",
        id(&definition), current_uri
    ));
    // The second request sees exactly the same unsaved document, so no
    // redundant didOpen or didChange may appear before the request.
    let references = receive(&mut reader);
    assert_method(&references, "textDocument/references");
    assert!(references.contains("\"includeDeclaration\":true"));
    send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":[]}}",
        id(&references)
    ));
    let change = receive(&mut reader);
    assert_method(&change, "textDocument/didChange");
    assert!(change.contains("\"version\":2"));
    if mode == "full-sync" {
        assert!(change.contains("中文🦀foo\\r\\n"));
        assert!(!change.contains("\"range\""));
    } else {
        assert!(change.contains("\"text\":\"中文\""));
        assert!(change.contains("\"range\":{"));
        assert!(has_position(&change, "start", 0, 0));
        assert!(has_position(&change, "end", 0, 0));
        assert!(!change.contains("🦀foo"));
    }
    let implementation = receive(&mut reader);
    assert_method(&implementation, "textDocument/implementation");
    assert!(has_position(&implementation, "position", 0, 4));
    send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":[{{\"uri\":\"{}\",\"range\":{{\"start\":{{\"line\":0,\"character\":4}},\"end\":{{\"line\":0,\"character\":7}}}}}},{{\"uri\":\"https://example.invalid/no.rs\",\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":0,\"character\":1}}}}}}]}}",
        id(&implementation), current_uri
    ));
    assert_method(&receive(&mut reader), "textDocument/didClose");
    let shutdown = receive(&mut reader);
    assert_method(&shutdown, "shutdown");
    send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":null}}",
        id(&shutdown)
    ));
    assert_method(&receive(&mut reader), "exit");
}
