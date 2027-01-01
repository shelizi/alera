//! The public `/mcp` endpoint against a computer played by the test.
use super::*;
use crate::{
    auth::RelayGrantInput,
    mcp_relay::{McpRelay, RuntimeLink},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use futures_util::FutureExt;
use reqwest::Response;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;

const MARKER: &str = "marker-that-must-not-be-stored";

struct Endpoint {
    fixture: Fixture<SqliteStore>,
    dir: tempfile::TempDir,
    relay: McpRelay,
    url: String,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Endpoint {
    async fn start() -> Self {
        let (dir, store) = sqlite().await;
        let fixture = Fixture::new(store, true).await;
        let tokens = fixture.server.tokens().clone();
        let relay = McpRelay::new(tokens.clone());
        let server = ExternalOAuth::new(
            Arc::new(fixture.store.clone()),
            tokens,
            fixture::settings(),
            relay.clone(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let app = server.router();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            fixture,
            dir,
            relay,
            url,
            task,
        }
    }

    async fn computer(&self, speaks_v2: bool) -> RuntimeLink {
        let key = URL_SAFE_NO_PAD.encode([2_u8; 32]);
        let lease = self
            .fixture
            .server
            .tokens()
            .issue_relay_grant(RelayGrantInput {
                account_id: self.fixture.account,
                runtime_id: "pc",
                client_id: "pc",
                role: "runtime",
                key_version: 1,
                client_public_key: &key,
                runtime_public_key: &key,
            })
            .await
            .unwrap();
        let link = self.relay.register(&lease, McpAccess::Full).unwrap();
        if speaks_v2 {
            link.speak_v2();
        }
        link
    }

    async fn send(&self, token: &str, headers: &[(&str, &str)], body: &Value) -> Response {
        let mut request = self.fixture.http.post(&self.url).json(body);
        if !token.is_empty() {
            request = request.bearer_auth(token);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send().await.unwrap()
    }

    async fn result(&self, token: &str, body: &Value) -> Value {
        let response = self.send(token, &[], body).await;
        assert_eq!(response.status(), 200);
        response.json::<Value>().await.unwrap()["result"].take()
    }
}

fn request(method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
}

fn call(tool: &str, arguments: Value) -> Value {
    request("tools/call", json!({"name":tool,"arguments":arguments}))
}

fn modern(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion":"2026-07-28",
        "io.modelcontextprotocol/clientCapabilities":{}});
    request(method, params)
}

fn modern_headers(method: &str) -> [(&str, &str); 3] {
    [
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", method),
        ("mcp-name", "read_file"),
    ]
}

fn code_of(result: &Value) -> &str {
    assert_eq!(result["isError"], true, "{result}");
    result["structuredContent"]["error"]["code"]
        .as_str()
        .unwrap()
}

/// Reads one call and answers it with `result`.
async fn answer_one(mut link: RuntimeLink, result: Value) -> Value {
    let frame = link.next_frame().await.unwrap();
    let frame: Value = serde_json::from_slice(&frame[6..]).unwrap();
    let payload = serde_json::to_vec(&json!({
        "type":"mcp.result","id":frame["id"],"result":result}))
    .unwrap();
    let mut wire = b"\x00\x04~mcp".to_vec();
    wire.extend(payload);
    assert!(link.accept_result(&wire).unwrap());
    frame
}

fn computer_result(content: Value) -> Value {
    json!({"content":[{"type":"text","text":"done"}],"structuredContent":content,"isError":false})
}

#[tokio::test]
async fn both_eras_list_the_tools_of_the_file() {
    let e = Endpoint::start().await;
    let (token, _) = e.fixture.grant("read").await;
    let initialized = e
        .result(
            &token,
            &request("initialize", json!({"protocolVersion":"2025-06-18"})),
        )
        .await;
    assert_eq!(initialized["protocolVersion"], "2025-06-18");
    let notified = e
        .send(
            &token,
            &[],
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        )
        .await;
    assert_eq!(notified.status(), 202);
    let legacy = e.result(&token, &request("tools/list", json!({}))).await;

    for method in ["server/discover", "tools/list"] {
        let body = modern(method, json!({}));
        let response = e.send(&token, &modern_headers(method), &body).await;
        assert_eq!(response.status(), 200, "{method}");
        let result = response.json::<Value>().await.unwrap()["result"].take();
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["cacheScope"], "private");
        if method == "tools/list" {
            assert_eq!(result["tools"], legacy["tools"]);
        }
    }

    let file: Vec<Value> =
        serde_json::from_str(include_str!("../mcp_public/external_mcp_tools.json")).unwrap();
    let listed = legacy["tools"].as_array().unwrap();
    assert_eq!(listed.len(), 11);
    for (tool, source) in listed.iter().zip(&file) {
        assert_eq!(tool["name"], source["name"]);
        assert_eq!(tool["inputSchema"], source["inputSchema"]);
        for hint in ["readOnlyHint", "destructiveHint", "openWorldHint"] {
            assert!(tool["annotations"][hint].is_boolean(), "{hint}");
        }
        let scopes = &tool["securitySchemes"][0]["scopes"];
        assert_eq!(scopes[0], "alera.read");
        assert_eq!(scopes[1].is_string(), source["access"] == "execute");
    }
}

#[tokio::test]
async fn refused_requests_answer_with_the_protocol_codes() {
    let e = Endpoint::start().await;
    let (token, _) = e.fixture.grant("read").await;
    let list = request("tools/list", json!({}));

    assert_eq!(
        e.fixture.http.get(&e.url).send().await.unwrap().status(),
        405
    );
    assert_eq!(
        e.fixture.http.delete(&e.url).send().await.unwrap().status(),
        405
    );
    let foreign = [("origin", "https://elsewhere.test")];
    assert_eq!(e.send(&token, &foreign, &list).await.status(), 403);
    let chatgpt = [("origin", "https://chatgpt.com")];
    assert_eq!(e.send(&token, &chatgpt, &list).await.status(), 200);

    let anonymous = e.send("", &[], &call("work_list", json!({}))).await;
    assert_eq!(anonymous.status(), 401);
    assert!(anonymous.headers().contains_key(header::WWW_AUTHENTICATE));
    let body: Value = anonymous.json().await.unwrap();
    let challenge = body["result"]["_meta"]["mcp/www_authenticate"][0]
        .as_str()
        .unwrap();
    assert!(challenge.contains("error=\"invalid_token\""));
    assert!(challenge.contains("error_description="));

    let write = e.send(&token, &[], &call("commit", json!({}))).await;
    assert_eq!(write.status(), 403);
    let body: Value = write.json().await.unwrap();
    assert!(body["result"]["_meta"]["mcp/www_authenticate"][0]
        .as_str()
        .unwrap()
        .contains("insufficient_scope"));

    let read = modern("tools/call", json!({"name":"read_file","arguments":{}}));
    for (headers, status, code) in [
        (modern_headers("tools/list"), 400, -32020),
        (
            [
                ("mcp-protocol-version", "2025-11-25"),
                ("mcp-method", "tools/call"),
                ("mcp-name", "read_file"),
            ],
            400,
            -32020,
        ),
    ] {
        let response = e.send(&token, &headers, &read).await;
        assert_eq!(response.status(), status);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], code);
    }
    let old = [("mcp-protocol-version", "2024-11-05")];
    let response = e.send(&token, &old, &list).await;
    assert_eq!(response.status(), 400);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32022);
    assert_eq!(body["error"]["data"]["supported"][0], "2026-07-28");

    let unknown = modern("resources/list", json!({}));
    let response = e
        .send(&token, &modern_headers("resources/list"), &unknown)
        .await;
    assert_eq!(response.status(), 404);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], -32601);
}

#[tokio::test]
async fn a_computer_that_is_away_old_or_overrun_has_its_own_code() {
    let e = Endpoint::start().await;
    let (token, _) = e.fixture.grant("write").await;
    let list = call("work_list", json!({}));
    assert_eq!(code_of(&e.result(&token, &list).await), "runtime_offline");
    let oversized = call("read_file", json!({"path":"x".repeat(9 * 1024)}));
    assert_eq!(code_of(&e.result(&token, &oversized).await), "too_large");
    let mut old = e.computer(false).await;
    assert_eq!(code_of(&e.result(&token, &list).await), "host_outdated");
    assert!(old.next_frame().now_or_never().is_none());

    let link = e.computer(true).await;
    let huge = computer_result(json!({"text":"x".repeat(300 * 1024)}));
    let (result, _) = tokio::join!(e.result(&token, &list), answer_one(link, huge));
    assert_eq!(code_of(&result), "too_large");

    // A change that failed half way keeps the paths it wrote.
    let half = json!({"content":[],"isError":true,
        "structuredContent":{"error":{"code":"internal","applied":["a.txt"]}}});
    let link = e.computer(true).await;
    let (result, _) = tokio::join!(e.result(&token, &list), answer_one(link, half.clone()));
    assert_eq!(result, half);
}

#[tokio::test]
async fn a_call_is_signed_over_its_bytes_and_nothing_is_stored() {
    let e = Endpoint::start().await;
    let (token, _) = e.fixture.grant("write").await;
    let link = e.computer(true).await;
    let body = call("search_text", json!({"claimId":"c","query":MARKER}));
    let reply = computer_result(json!({"found":MARKER}));
    let (result, frame) = tokio::join!(e.result(&token, &body), answer_one(link, reply.clone()));
    assert_eq!(result, reply);
    assert_eq!(frame["v"], 2);
    assert_eq!(frame["tool"], "search_text");
    let arguments = frame["argumentsJson"].as_str().unwrap();
    assert!(arguments.contains(MARKER));
    let grant = frame["grant"].as_str().unwrap();
    let claims = e.fixture.server.tokens().verify_mcp_call(grant).unwrap();
    assert_eq!(
        claims.args_sha256(),
        hex::encode(Sha256::digest(arguments.as_bytes()))
    );
    for entry in std::fs::read_dir(e.dir.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes
            .windows(MARKER.len())
            .any(|window| window == MARKER.as_bytes()));
    }
}

#[tokio::test]
async fn a_grant_has_four_calls_at_once() {
    let e = Arc::new(Endpoint::start().await);
    let (token, _) = e.fixture.grant("read").await;
    let mut link = e.computer(true).await;
    let mut waiting = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let (e, token) = (e.clone(), token.clone());
        waiting.spawn(async move { e.result(&token, &call("work_list", json!({}))).await });
        // The frame shows that this call holds its place.
        assert!(link.next_frame().await.is_some());
    }
    let fifth = e.result(&token, &call("work_list", json!({}))).await;
    assert_eq!(code_of(&fifth), "runtime_busy");
    waiting.abort_all();
}

#[tokio::test]
async fn what_the_computer_does_not_allow_is_a_tool_result() {
    let e = Endpoint::start().await;
    let (token, _) = e.fixture.grant("write").await;
    let (account, store) = (e.fixture.account, &e.fixture.store);
    for (access, tool) in [(McpAccess::Read, "commit"), (McpAccess::Off, "work_list")] {
        store.device(account, "pc", access).await;
        let result = e.result(&token, &call(tool, json!({}))).await;
        assert_eq!(code_of(&result), "access_denied", "{tool}");
    }
    // Other methods keep the HTTP refusal.
    let list = request("tools/list", json!({}));
    assert_eq!(e.send(&token, &[], &list).await.status(), 403);
}

#[tokio::test]
async fn read_only_takes_and_reports_work_but_changes_no_file() {
    let e = Arc::new(Endpoint::start().await);
    let (token, _) = e.fixture.grant("read").await;
    let mut link = e.computer(true).await;
    for tool in ["work_claim", "work_report"] {
        let (server, sent) = (e.clone(), token.clone());
        let waiting =
            tokio::spawn(async move { server.result(&sent, &call(tool, json!({}))).await });
        // The call given up before may still send its cancel first.
        let frame = loop {
            let frame = link.next_frame().await.unwrap();
            let frame: Value = serde_json::from_slice(&frame[6..]).unwrap();
            if frame["type"] == "mcp.call" {
                break frame;
            }
        };
        let grant = frame["grant"].as_str().unwrap();
        let claims = URL_SAFE_NO_PAD
            .decode(grant.split('.').nth(1).unwrap())
            .unwrap();
        let claims: Value = serde_json::from_slice(&claims).unwrap();
        assert_eq!(claims["access"], "read", "{tool}");
        assert_eq!(claims["canWrite"], false, "{tool}");
        waiting.abort();
    }
    for tool in ["apply_patch", "commit"] {
        let response = e.send(&token, &[], &call(tool, json!({}))).await;
        assert_eq!(response.status(), 403, "{tool}");
    }
}
