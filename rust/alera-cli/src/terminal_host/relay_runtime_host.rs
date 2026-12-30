//! Another computer of the account at the other end of a relay connection.
//! Its requests are answered here and never reach the dispatcher of phones.
use super::*;
use crate::terminal_host::peer_access::{PeerIdentity, Standing};
use tokio::sync::mpsc::Receiver;

pub(super) const NOT_ACCEPTING: u16 = 4005;
const REFUSED: u16 = 4004;
/// Far above what a person or a well-behaved Host causes.
const MAX_REQUESTS: usize = 240;
/// Ordinary requests stay strictly bounded.
const MAX_REQUEST_BYTES: usize = 48 * 1024;
/// Fits a single 512 KiB base64-encoded `peer.file` chunk plus envelope metadata.
const MAX_FILE_REQUEST_BYTES: usize = 768 * 1024;
/// Slow lines need this long for one part of a file. The other computer waits
/// 30 seconds for the answer.
const PARTIAL_FRAGMENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(25);

fn is_peer_file_envelope(clear: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct KindOnly {
        #[serde(rename = "type")]
        kind: String,
    }
    serde_json::from_slice::<KindOnly>(clear).is_ok_and(|env| env.kind == "peer.file")
}

pub(super) struct HostPeer {
    pub access: Arc<PeerAccess>,
    pub peer: PeerIdentity,
    pub route: String,
    pub runtime_id: String,
    pub public_key: String,
    pub output: Sender<socket_writer::Envelope>,
    pub inbox: UnboundedSender<ServerCommand>,
}

impl HostPeer {
    /// Ends with an error when the permission is gone, which closes the
    /// connection.
    async fn check(&self, lifetime: &socket_writer::PeerLifetime) -> anyhow::Result<()> {
        let code = match self.access.standing(&self.peer).await {
            Standing::Closed => NOT_ACCEPTING,
            Standing::Revoked => REFUSED,
            _ => return Ok(()),
        };
        lifetime.close_code.store(code, Ordering::Release);
        anyhow::bail!("the other computer may not connect")
    }

    pub async fn serve(
        self,
        mut incoming: Receiver<peer::Packet>,
        lifetime: &Arc<socket_writer::PeerLifetime>,
        mut receive: relay_crypto::RelaySession,
        mut send: relay_crypto::RelaySession,
    ) -> anyhow::Result<()> {
        // Each request is checked by itself, so nothing is missed before this.
        let mut changed = self.access.subscribe();
        let mut fragments = relay_wire::FragmentReassembler::default();
        let mut partial_since: Option<tokio::time::Instant> = None;
        let mut handled = 0usize;
        while handled < MAX_REQUESTS {
            let packet = loop {
                tokio::select! {
                    biased;
                    _ = changed.changed() => self.check(lifetime).await?,
                    packet = incoming.recv() => {
                        break packet.ok_or_else(|| anyhow::anyhow!("relay peer disconnected"))?;
                    }
                    _ = tokio::time::sleep_until(
                        partial_since
                            .map(|at| at + PARTIAL_FRAGMENT_TIMEOUT)
                            .unwrap_or_else(|| tokio::time::Instant::now() + std::time::Duration::from_secs(86400))
                    ), if partial_since.is_some() => {
                        lifetime.close_code.store(REFUSED, Ordering::Release);
                        anyhow::bail!("relay fragments expired");
                    }
                }
            };
            if !lifetime.valid() {
                anyhow::bail!("relay authorization expired");
            }
            let Some(envelope) = fragments.accept(&packet.payload).map_err(|_| {
                lifetime.close_code.store(REFUSED, Ordering::Release);
                anyhow::anyhow!("invalid fragment from another computer")
            })?
            else {
                if partial_since.is_none() {
                    partial_since = Some(tokio::time::Instant::now());
                }
                continue;
            };
            partial_since = None;
            handled += 1;
            let clear = (envelope.len() <= MAX_FILE_REQUEST_BYTES)
                .then(|| receive.open(&envelope).ok())
                .flatten();
            let Some(clear) = clear else {
                lifetime.close_code.store(REFUSED, Ordering::Release);
                anyhow::bail!("invalid request of another computer");
            };
            if clear.len() > MAX_REQUEST_BYTES && !is_peer_file_envelope(&clear) {
                lifetime.close_code.store(REFUSED, Ordering::Release);
                anyhow::bail!("oversized non-file request from another computer");
            }
            let own = (self.runtime_id.as_str(), self.public_key.as_str());
            let remaining =
                lifetime.expires_at.load(Ordering::Acquire) - chrono::Utc::now().timestamp();
            if remaining <= 0 {
                anyhow::bail!("relay authorization expired")
            }
            let answer = tokio::time::timeout(
                std::time::Duration::from_secs(remaining as u64),
                self.access
                    .handle(&self.peer, own, &clear, Some(&self.inbox)),
            )
            .await??;
            if answer.tell_apps {
                let _ = self.inbox.send(ServerCommand::PeerAccessChanged);
            }
            let sealed = send
                .seal(&serde_json::to_vec(&answer.reply)?)
                .map_err(|_| anyhow::anyhow!("relay encryption failed"))?;
            socket_writer::enqueue(&self.output, &self.route, &sealed, lifetime).await?;
            // It was told why, and has no reason to stay.
            self.check(lifetime).await?;
        }
        anyhow::bail!("too many requests in one connection")
    }
}
