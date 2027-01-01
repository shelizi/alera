//! Owned native child processes and bounded loopback readiness checks.
use super::super::{optional_value, supervisor_profile::Profile};
use super::{save, Phase, Record, GENERATION, STOP_TIMEOUT};
use crate::database::DatabaseDriver;
use anyhow::{ensure, Context};
use serde_json::{json, Value};
use std::{
    net::SocketAddr,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use uuid::Uuid;
pub(super) struct Children {
    relay: Option<Child>,
    admin: Option<Child>,
}
impl Children {
    pub(super) fn spawn(
        generation: Uuid,
        dir: &Path,
        profile: Option<&Profile>,
    ) -> anyhow::Result<Self> {
        let exe = std::env::current_exe()?;
        let mut children = Self {
            relay: None,
            admin: None,
        };
        for (name, slot) in [
            ("serve", &mut children.relay),
            ("web-admin", &mut children.admin),
        ] {
            #[allow(clippy::disallowed_methods)] // The supervisor starts its own binary.
            let mut command = Command::new(&exe);
            command
                .args(["private", name])
                .env(GENERATION, generation.to_string())
                .stdin(Stdio::null());
            if let Some(profile) = profile {
                profile.apply(dir, &mut command)?;
            }
            // The native supervisor itself is privileged to start both. Avoid
            // passing the other role's application credentials to either child.
            let remove: &[&str] = if name == "serve" {
                &[
                    "ALERA_WEB_ADMIN_KEY",
                    "ALERA_WEB_ADMIN_KEY_FILE",
                    "ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE",
                ]
            } else {
                &[
                    "ALERA_SIGNING_SEED_B64URL",
                    "ALERA_SIGNING_SEED_B64URL_FILE",
                    "ALERA_GOOGLE_CLIENT_SECRET",
                    "ALERA_GOOGLE_CLIENT_SECRET_FILE",
                    "ALERA_GITHUB_CLIENT_SECRET",
                    "ALERA_GITHUB_CLIENT_SECRET_FILE",
                ]
            };
            for key in remove {
                command.env_remove(key);
            }
            *slot = Some(command.spawn().context("start private supervised child")?);
        }
        Ok(children)
    }
    pub(super) fn alive(&mut self) -> anyhow::Result<bool> {
        for child in [&mut self.relay, &mut self.admin] {
            if child
                .as_mut()
                .context("child missing")?
                .try_wait()?
                .is_some()
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn all_stopped(&mut self) -> anyhow::Result<bool> {
        let mut stopped = true;
        for child in [&mut self.relay, &mut self.admin] {
            if let Some(process) = child {
                if let Some(status) = process.try_wait()? {
                    ensure!(
                        status.success(),
                        "supervised child did not exit cleanly; offline work blocked"
                    );
                    *child = None;
                } else {
                    stopped = false;
                }
            }
        }
        Ok(stopped)
    }
    pub(super) async fn stop(&mut self) -> anyhow::Result<()> {
        let deadline = Instant::now() + STOP_TIMEOUT;
        loop {
            if self.all_stopped()? {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "graceful shutdown did not finish; offline work blocked"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}
impl Drop for Children {
    fn drop(&mut self) {
        // Only children created by this supervisor, never discovered PIDs.
        // A forced stop is not proof of a clean shutdown and never authorizes
        // offline work; the parent records needsReview on that path.
        for child in [&mut self.relay, &mut self.admin].into_iter().flatten() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
pub(super) struct Probes {
    relay: SocketAddr,
    admin: SocketAddr,
    authority: String,
    client: reqwest::Client,
}
impl Probes {
    pub(super) fn from_env() -> anyhow::Result<Self> {
        let relay: SocketAddr = optional_value("ALERA_BIND")?
            .unwrap_or_else(|| "127.0.0.1:6769".into())
            .parse()?;
        let admin: SocketAddr = optional_value("ALERA_WEB_ADMIN_BIND")?
            .unwrap_or_else(|| "127.0.0.1:6770".into())
            .parse()?;
        ensure!(
            relay.ip().is_loopback()
                && admin.ip().is_loopback()
                && relay.port() != 0
                && admin.port() != 0
                && relay != admin,
            "distinct fixed loopback listeners required"
        );
        let origin =
            optional_value("ALERA_WEB_ADMIN_ORIGIN")?.unwrap_or_else(|| format!("http://{admin}"));
        let url = url::Url::parse(&origin)?;
        let authority = url.host_str().context("admin origin missing host")?;
        let authority = match url.port() {
            Some(port) => format!("{authority}:{port}"),
            None => authority.to_owned(),
        };
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            relay,
            admin,
            authority,
            client,
        })
    }
    pub(super) fn available(&self) -> anyhow::Result<()> {
        let _relay =
            std::net::TcpListener::bind(self.relay).context("Relay port already in use")?;
        let _admin =
            std::net::TcpListener::bind(self.admin).context("Web Admin port already in use")?;
        Ok(())
    }
    async fn healthy(&self) -> bool {
        let relay = self
            .client
            .get(format!("http://{}/health", self.relay))
            .send()
            .await;
        let admin = self
            .client
            .get(format!("http://{}/", self.admin))
            .header("Host", &self.authority)
            .send()
            .await;
        relay.is_ok_and(|r| r.status().is_success()) && admin.is_ok_and(|r| r.status().is_success())
    }
    pub(super) async fn verify_active(&self, driver: DatabaseDriver) -> anyhow::Result<()> {
        // The public health endpoint is not proof that the management store
        // opened the selected database. Perform an authenticated loopback
        // probe using the configured operator key without printing it.
        let key = super::super::configured_secret("ALERA_WEB_ADMIN_KEY")?
            .context("operator key required")?;
        let origin = optional_value("ALERA_WEB_ADMIN_ORIGIN")?
            .unwrap_or_else(|| format!("http://{}", self.admin));
        let base = format!("http://{}", self.admin);
        let login = self
            .client
            .post(format!("{base}/api/login"))
            .header("Host", &self.authority)
            .header("Origin", &origin)
            .header("X-Alera-Admin", "1")
            .json(&json!({"key":key}))
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("activation admin login probe failed"))?;
        ensure!(
            login.status().is_success(),
            "activation admin login probe rejected"
        );
        let cookie = login
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .context("activation admin session missing")?
            .to_owned();
        let result = async {
            let status = self
                .client
                .get(format!("{base}/api/status"))
                .header("Host", &self.authority)
                .header("X-Alera-Admin", "1")
                .header("Cookie", &cookie)
                .send()
                .await?;
            ensure!(
                status.status().is_success(),
                "activation database health probe failed"
            );
            let report: Value = status.json().await?;
            ensure!(
                report["storage"] == driver.as_str() && report["database"].is_object(),
                "activation driver or database health mismatch"
            );
            Ok::<(), anyhow::Error>(())
        }
        .await;
        let _ = self
            .client
            .post(format!("{base}/api/logout"))
            .header("Host", &self.authority)
            .header("Origin", &origin)
            .header("X-Alera-Admin", "1")
            .header("Cookie", &cookie)
            .json(&json!({}))
            .send()
            .await;
        result.map_err(|_| anyhow::anyhow!("activation authenticated database health probe failed"))
    }
    pub(super) async fn wait(
        &self,
        dir: &Path,
        record: &mut Record,
        children: &mut Children,
    ) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            ensure!(children.alive()?, "private child exited before readiness");
            if self.healthy().await {
                ensure!(children.alive()?, "private child exited during readiness");
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "private child health check failed"
            );
            save(dir, record, Phase::Starting)?;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
}
