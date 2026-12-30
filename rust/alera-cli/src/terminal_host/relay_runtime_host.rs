//! Another computer of the account at the other end of a relay connection.
//! Its requests are answered here and never reach the dispatcher of phones.
use super::*;
use crate::terminal_host::peer_access::{PeerIdentity, Standing};
use tokio::sync::mpsc::Receiver;

pub(super) const NOT_ACCEPTING: u16 = 4005;
const REFUSED: u16 = 4004;
/// Far above what a person or a well-behaved Host causes.
const MAX_REQUESTS: usize = 240;
/// Larger requests would have to be put together from parts first.
const MAX_REQUEST_BYTES: usize = 48 * 1024;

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
        for _ in 0..MAX_REQUESTS {
            let packet = loop {
                tokio::select! {
                    biased;
                    _ = changed.changed() => self.check(lifetime).await?,
                    packet = incoming.recv() => {
                        break packet.ok_or_else(|| anyhow::anyhow!("relay peer disconnected"))?;
                    }
                }
            };
            if !lifetime.valid() {
                anyhow::bail!("relay authorization expired");
            }
            let clear = (packet.payload.len() <= MAX_REQUEST_BYTES)
                .then(|| receive.open(&packet.payload).ok())
                .flatten();
            let Some(clear) = clear else {
                lifetime.close_code.store(REFUSED, Ordering::Release);
                anyhow::bail!("invalid request of another computer");
            };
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
