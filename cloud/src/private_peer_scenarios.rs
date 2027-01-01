//! Hosts that connect to other Hosts of the account, over the real HTTP and
//! WebSocket surface. Both private storage engines include this file.
use super::devices::{encoded, ok, public, Actor};
use super::*;
use crate::mobile_relay::HOST_PREFIX;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
    MaybeTlsStream, WebSocketStream,
};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

impl Fixture {
    async fn peer_grant(&self, token: &str, runtime: &str) -> (u16, Value) {
        let body = json!({"runtimeId":runtime,"role":"peer"});
        let response = self
            .post("/v1/relay/grants", body, Some(token))
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }
    async fn hosts(&self, token: &str) -> (u16, Value) {
        self.read(token, "/v1/runtime/peers").await
    }
    async fn relay(&self, runtime: &str, grant: &str) -> Result<Socket, u16> {
        let url = format!("{}/v1/relay/{runtime}", self.base).replacen("http", "ws", 1);
        let mut request = url.into_client_request().unwrap();
        let headers = request.headers_mut();
        headers.insert("Authorization", format!("Bearer {grant}").parse().unwrap());
        match connect_async(request).await {
            Ok((socket, _)) => Ok(socket),
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) => Err(r.status().as_u16()),
            Err(error) => panic!("{error}"),
        }
    }
    /// The server registers a connection just after it accepted it, so this
    /// waits until `seen_by` can see the Host.
    async fn own_socket(&self, host: &Actor<'_>, seen_by: Option<&Actor<'_>>) -> Socket {
        let grant: Value = self.grant(&host.token, host.id).await.json().await.unwrap();
        let grant = grant["grant"].as_str().unwrap();
        let socket = self.relay(host.id, grant).await.unwrap();
        let online = async {
            while let Some(other) = seen_by {
                let (_, listed) = self.hosts(&other.token).await;
                let mut hosts = listed["hosts"].as_array().unwrap().iter();
                if hosts.any(|h| h["id"] == host.id && h["online"] == true) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), online)
            .await
            .unwrap();
        socket
    }
    async fn peer_socket(&self, from: &Actor<'_>, to: &str) -> Socket {
        let proof = self
            .relay_proof((&from.token, from.id, &from.key), to, "peer")
            .await;
        let body = json!({"runtimeId":to,"role":"peer","deviceProof":proof});
        let response = self
            .post("/v1/relay/grants", body, Some(&from.token))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let grant: Value = response.json().await.unwrap();
        self.relay(to, grant["grant"].as_str().unwrap())
            .await
            .unwrap()
    }
}
fn frame(route: &str, payload: &[u8]) -> Message {
    let mut bytes = (route.len() as u16).to_be_bytes().to_vec();
    bytes.extend_from_slice(route.as_bytes());
    bytes.extend_from_slice(payload);
    Message::Binary(bytes.into())
}
async fn next(socket: &mut Socket) -> Message {
    let next = async {
        loop {
            match socket.next().await.unwrap().unwrap() {
                Message::Ping(_) | Message::Pong(_) => {}
                message => return message,
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(12), next)
        .await
        .unwrap()
}

pub(super) async fn hosts_of_an_account_reach_each_other_only_with_a_peer_grant(f: Fixture) {
    let laptop = f.approved("laptop", "runtime", Role::Runtime, 1).await;
    let studio = f.approved("studio", "runtime", Role::Runtime, 2).await;
    let phone = f.approved("phone", "mobile", Role::Mobile, 3).await;
    // Signed in with the password, but nobody approved it.
    let pending = f.device("pending", "runtime", 4).await;

    let (status, listed) = f.hosts(&laptop.token).await;
    assert_eq!(status, 200);
    let listed = listed["hosts"].as_array().unwrap().clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], "studio");
    assert_eq!(listed[0]["relayPublicKey"], encoded(&studio.key));
    assert_eq!(listed[0]["online"], false);
    for (token, code) in [
        (&phone.token, "runtime_client_required"),
        (&pending.token, "relay_disabled"),
    ] {
        let (status, body) = f.hosts(token).await;
        assert_eq!((status, &body["error"]["code"]), (403, &json!(code)));
    }

    // Without the role nothing changed for a Host.
    assert_eq!(f.grant(&laptop.token, "studio").await.status(), 403);
    for (token, target, refused) in [
        (&phone.token, "studio", 403),
        (&laptop.token, "laptop", 403),
        (&laptop.token, "pending", 404),
        (&laptop.token, "nobody", 404),
        (&pending.token, "studio", 404),
    ] {
        assert_eq!(f.peer_grant(token, target).await.0, refused, "{target}");
    }
    let (status, grant) = f.peer_grant(&laptop.token, "studio").await;
    assert_eq!(status, 200);
    assert_eq!(grant["clientKind"], "peer");
    assert_eq!(grant["clientId"], "laptop");
    assert_eq!(grant["runtimePublicKey"], encoded(&studio.key));
    let token = grant["grant"].as_str().unwrap();
    // Studio is not connected, and the grant is for no other Host.
    assert_eq!(f.relay("studio", token).await.err(), Some(503));
    assert_eq!(f.relay("laptop", token).await.err(), Some(401));

    let mut host = f.own_socket(&studio, Some(&laptop)).await;
    let mut peer = f.relay("studio", token).await.unwrap();
    let route = format!("{HOST_PREFIX}laptop");
    peer.send(frame(&route, b"sealed")).await.unwrap();
    assert_eq!(next(&mut host).await, frame(&route, b"sealed"));
    host.send(frame(&route, b"answer")).await.unwrap();
    assert_eq!(next(&mut peer).await, frame(&route, b"answer"));
    // One use, like every other grant.
    assert_eq!(f.relay("studio", token).await.err(), Some(409));
    let (_, listed) = f.hosts(&laptop.token).await;
    assert_eq!(listed["hosts"][0]["online"], true);
    // Being connected to another Host does not make a Host reachable.
    let (_, listed) = f.hosts(&studio.token).await;
    assert_eq!(listed["hosts"][0]["online"], false);

    // It cannot speak for a phone.
    peer.send(frame("phone", b"forged")).await.unwrap();
    assert!(matches!(next(&mut peer).await, Message::Close(_)));
    assert_eq!(next(&mut host).await, frame(&route, b""));
}

pub(super) async fn a_disabled_host_loses_its_connections_to_other_hosts(f: Fixture) {
    let laptop = f.approved("laptop", "runtime", Role::Runtime, 1).await;
    let studio = f.approved("studio", "runtime", Role::Runtime, 2).await;
    let mut host = f.own_socket(&studio, Some(&laptop)).await;
    // What MCP clients may do with the Host does not reach its connections.
    f.store
        .set_policy(f.account, Role::Runtime, "laptop", true, McpAccess::Read)
        .await
        .unwrap();
    let mut peer = f.peer_socket(&laptop, "studio").await;
    let route = format!("{HOST_PREFIX}laptop");
    peer.send(frame(&route, b"one")).await.unwrap();
    assert_eq!(next(&mut host).await, frame(&route, b"one"));

    let turn_off = ["disable", "runtime", "laptop", ""];
    assert_eq!(f.change(&studio, turn_off).await, ok());
    assert!(matches!(next(&mut peer).await, Message::Close(_)));
    assert_eq!(f.peer_grant(&laptop.token, "studio").await.0, 404);
    assert_eq!(f.hosts(&laptop.token).await.0, 403);

    // A new key is a new device: it waits for an approval again.
    let key = public(&super::devices::private(9));
    assert_eq!(f.key(&laptop.token, key, 2).await.status(), 200);
    assert_eq!(f.peer_grant(&laptop.token, "studio").await.0, 404);
}

/// A phone chooses its own ID, so it may not look like a Host.
pub(super) async fn a_phone_cannot_take_the_route_of_a_host(f: Fixture) {
    let studio = f.approved("studio", "runtime", Role::Runtime, 2).await;
    let id = format!("{HOST_PREFIX}laptop");
    let phone = f.approved(&id, "mobile", Role::Mobile, 3).await;
    let _host = f.own_socket(&studio, None).await;
    assert!(!f.grant(&phone.token, "studio").await.status().is_success());
}
