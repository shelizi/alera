//! TLS identity and interface selection for the opt-in LAN gateway.

use std::{
    net::{IpAddr, Ipv4Addr, UdpSocket},
    sync::Arc,
};

use anyhow::{bail, Context as _, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_rustls::{
    rustls::{
        self,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    },
    TlsAcceptor,
};
use zeroize::Zeroizing;

const SERVICE: &str = "dev.leynier.alera.mobile-lan-tls";

pub(crate) fn available_addresses() -> Result<Vec<Ipv4Addr>> {
    let mut addresses: Vec<_> = if_addrs::get_if_addrs()?
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        })
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    Ok(addresses)
}

pub(crate) fn resolve_address(requested: Option<&str>) -> Result<Ipv4Addr> {
    let addresses = available_addresses()?;
    if let Some(requested) = requested {
        let ip: Ipv4Addr = requested
            .parse()
            .context("LAN bind host must be a private IPv4 address")?;
        if ip.is_private() && addresses.contains(&ip) {
            return Ok(ip);
        }
        bail!("LAN bind host must be assigned to this machine and use a private IPv4 address");
    }
    if addresses.len() == 1 {
        return Ok(addresses[0]);
    }
    // UDP connect selects the default route without transmitting packets.
    if let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        if socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).is_ok() {
            if let Ok(address) = socket.local_addr() {
                if let IpAddr::V4(ip) = address.ip() {
                    if addresses.contains(&ip) {
                        return Ok(ip);
                    }
                }
            }
        }
    }
    if addresses.is_empty() {
        bail!("No private LAN IPv4 address is assigned to this machine");
    }
    bail!("Multiple private IPv4 addresses are available; select one explicitly: {addresses:?}");
}

#[derive(Serialize, Deserialize)]
pub(crate) struct LanIdentity {
    certificate_b64: String,
    private_key_b64: String,
}

impl Drop for LanIdentity {
    fn drop(&mut self) {
        use zeroize::Zeroize as _;
        self.private_key_b64.zeroize();
    }
}

impl LanIdentity {
    fn generate() -> Result<Self> {
        let key = rcgen::KeyPair::generate()?;
        let params = rcgen::CertificateParams::new(vec!["alera-lan.local".to_string()])?;
        let certificate = params.self_signed(&key)?;
        Ok(Self {
            certificate_b64: STANDARD.encode(certificate.der().as_ref()),
            private_key_b64: STANDARD.encode(key.serialize_der()),
        })
    }

    pub(crate) fn fingerprint(&self) -> Result<String> {
        Ok(hex::encode(Sha256::digest(
            STANDARD.decode(&self.certificate_b64)?,
        )))
    }

    pub(crate) fn acceptor(&self) -> Result<TlsAcceptor> {
        let certificate = CertificateDer::from(STANDARD.decode(&self.certificate_b64)?);
        let key = PrivatePkcs8KeyDer::from(STANDARD.decode(self.private_key_b64.as_bytes())?);
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key.into())?;
        Ok(TlsAcceptor::from(Arc::new(config)))
    }
}

pub(crate) async fn load_identity(
    runtime_id: String,
    create_if_missing: bool,
) -> Result<LanIdentity> {
    tokio::task::spawn_blocking(move || {
        let entry = crate::native_credential_entry::native_credential_entry(SERVICE, &runtime_id)
            .context("LAN TLS requires the OS credential store")?;
        match entry.get_password() {
            Ok(value) => {
                let value = Zeroizing::new(value);
                let identity: LanIdentity = serde_json::from_str(&value).context(
                    "Stored LAN TLS identity is invalid; refusing to rotate it silently",
                )?;
                identity.acceptor()?;
                Ok(identity)
            }
            Err(crate::native_credential_entry::Error::NoEntry) if create_if_missing => {
                let identity = LanIdentity::generate()?;
                let value = Zeroizing::new(serde_json::to_string(&identity)?);
                entry
                    .set_password(&value)
                    .context("Could not save LAN TLS identity securely")?;
                Ok(identity)
            }
            Err(error) => Err(error).context("Could not read LAN TLS identity"),
        }
    })
    .await
    .context("LAN TLS credential task failed")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_roundtrip_preserves_pin_and_tls_key() {
        let identity = LanIdentity::generate().unwrap();
        let serialized = serde_json::to_string(&identity).unwrap();
        let restored: LanIdentity = serde_json::from_str(&serialized).unwrap();
        assert_eq!(
            identity.fingerprint().unwrap(),
            restored.fingerprint().unwrap()
        );
        assert_eq!(restored.fingerprint().unwrap().len(), 64);
        restored.acceptor().unwrap();
        assert_ne!(
            identity.fingerprint().unwrap(),
            LanIdentity::generate().unwrap().fingerprint().unwrap()
        );
    }

    #[test]
    fn wildcard_loopback_and_public_addresses_are_rejected() {
        for address in ["0.0.0.0", "127.0.0.1", "8.8.8.8", "::1"] {
            assert!(resolve_address(Some(address)).is_err());
        }
    }
}
