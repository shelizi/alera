//! Local desktop-only language approval wire contract. The Host remains the
//! authority; these types validate the review and acknowledgement, not trust.
use super::npm::local_absolute;
use super::providers::{LocalLanguageServer, LANGUAGES};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid or stale local language approval response",
    )
}

fn text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.len() <= limit && !value.chars().any(char::is_control)
}

fn revision(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceRequest {
    pub workspace_id: String,
}

impl WorkspaceRequest {
    pub fn validate(&self) -> io::Result<()> {
        if text(&self.workspace_id, 256) {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderDescription {
    pub id: String,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageDescription {
    pub language: String,
    pub providers: Vec<ProviderDescription>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DesktopApprovalSnapshot {
    pub workspace_id: String,
    pub instance_id: String,
    pub root: String,
    pub revision: String,
    pub servers: BTreeMap<String, LocalLanguageServer>,
    pub enabled_languages: Vec<String>,
    pub catalog: Vec<LanguageDescription>,
    pub startup_sealed: bool,
    pub session_only: bool,
    // Older session-only Host had no storage status. Persistent Host must
    // explicitly attest its credential storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_available: Option<bool>,
}

impl DesktopApprovalSnapshot {
    pub fn can_edit(&self) -> bool {
        self.storage_available.unwrap_or(self.session_only)
    }

    pub fn validate(&self, workspace_id: &str) -> io::Result<()> {
        if self.workspace_id != workspace_id
            || !text(workspace_id, 256)
            || !text(&self.instance_id, 256)
            || !text(&self.root, 4096)
            || !local_absolute(Path::new(&self.root))
            || !revision(&self.revision)
            || (!self.session_only && self.storage_available.is_none())
            || self.catalog.len() != LANGUAGES.len()
            || self.servers.len() > LANGUAGES.len()
            || self.enabled_languages.len() > LANGUAGES.len()
        {
            return Err(invalid());
        }
        let mut languages = BTreeSet::new();
        for entry in &self.catalog {
            let language = LANGUAGES
                .iter()
                .find(|language| language.settings_id == entry.language)
                .ok_or_else(invalid)?;
            if !languages.insert(entry.language.as_str())
                || language.providers.len() != entry.providers.len()
            {
                return Err(invalid());
            }
            let mut ids = BTreeSet::new();
            for provider in &entry.providers {
                if !ids.insert(provider.id.as_str())
                    || !language.providers.iter().any(|expected| {
                        expected.id == provider.id
                            && expected.program == provider.program
                            && expected
                                .default_args
                                .iter()
                                .copied()
                                .eq(provider.args.iter().map(String::as_str))
                    })
                {
                    return Err(invalid());
                }
            }
        }
        if self
            .servers
            .iter()
            .any(|(language, server)| !server.valid_shape(language))
        {
            return Err(invalid());
        }
        let mut enabled = BTreeSet::new();
        if self
            .enabled_languages
            .iter()
            .any(|language| !self.servers.contains_key(language) || !enabled.insert(language))
            || (!self.can_edit() && !self.enabled_languages.is_empty())
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn edit(
        &self,
        language: &str,
        server: Option<LocalLanguageServer>,
    ) -> io::Result<DesktopApprovalEdit> {
        if !self.can_edit() {
            return Err(invalid());
        }
        let edit = DesktopApprovalEdit {
            workspace_id: self.workspace_id.clone(),
            instance_id: self.instance_id.clone(),
            root: self.root.clone(),
            expected_revision: self.revision.clone(),
            language: language.into(),
            server,
            confirmed: false,
        };
        edit.validate(false)?;
        Ok(edit)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DesktopApprovalEdit {
    pub workspace_id: String,
    pub instance_id: String,
    pub root: String,
    pub expected_revision: String,
    pub language: String,
    pub server: Option<LocalLanguageServer>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub confirmed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl DesktopApprovalEdit {
    pub fn validate(&self, confirmed: bool) -> io::Result<()> {
        if self.confirmed != confirmed
            || !text(&self.workspace_id, 256)
            || !text(&self.instance_id, 256)
            || !text(&self.root, 4096)
            || !local_absolute(Path::new(&self.root))
            || !revision(&self.expected_revision)
            || !LANGUAGES
                .iter()
                .any(|language| language.settings_id == self.language)
            || self
                .server
                .as_ref()
                .is_some_and(|server| !server.valid_shape(&self.language))
        {
            return Err(invalid());
        }
        Ok(())
    }

    /// Review may canonicalize paths, but never changes provider, scope,
    /// revision, or direct-vs-Node launch mode.
    pub fn validate_review(&self, request: &Self) -> io::Result<()> {
        self.validate(false)?;
        request.validate(false)?;
        if self.workspace_id != request.workspace_id
            || self.instance_id != request.instance_id
            || self.root != request.root
            || self.expected_revision != request.expected_revision
            || self.language != request.language
            || self
                .server
                .as_ref()
                .map(|s| (&s.provider_id, s.node_entrypoint.is_some()))
                != request
                    .server
                    .as_ref()
                    .map(|s| (&s.provider_id, s.node_entrypoint.is_some()))
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn validate_receipt(&self, receipt: &DesktopApprovalSnapshot) -> io::Result<()> {
        self.validate(true)?;
        receipt.validate(&self.workspace_id)?;
        if receipt.instance_id != self.instance_id
            || receipt.root != self.root
            || receipt.revision == self.expected_revision
            || !receipt.can_edit()
            || receipt.servers.get(&self.language) != self.server.as_ref()
            || receipt.enabled_languages.contains(&self.language) != self.server.is_some()
        {
            return Err(invalid());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> String {
        if cfg!(windows) {
            "C:\\Projects\\demo".into()
        } else {
            "/projects/demo".into()
        }
    }
    fn executable() -> String {
        if cfg!(windows) {
            "C:\\Tools\\rust-analyzer.exe".into()
        } else {
            "/tools/rust-analyzer".into()
        }
    }
    fn snapshot() -> DesktopApprovalSnapshot {
        DesktopApprovalSnapshot {
            workspace_id: "ws".into(),
            instance_id: "instance".into(),
            root: root(),
            revision: "00000000-0000-4000-8000-000000000001".into(),
            servers: BTreeMap::new(),
            enabled_languages: vec![],
            catalog: LANGUAGES
                .iter()
                .map(|language| LanguageDescription {
                    language: language.settings_id.into(),
                    providers: language
                        .providers
                        .iter()
                        .map(|p| ProviderDescription {
                            id: p.id.into(),
                            program: p.program.into(),
                            args: p.default_args.iter().map(|s| s.to_string()).collect(),
                        })
                        .collect(),
                })
                .collect(),
            startup_sealed: false,
            session_only: false,
            storage_available: Some(true),
        }
    }

    #[test]
    fn local_approval_review_and_receipt_bind_exact_workspace_and_provider() {
        let original = snapshot();
        original.validate("ws").unwrap();
        let server = LocalLanguageServer {
            provider_id: "rust.rust-analyzer".into(),
            executable: executable(),
            node_entrypoint: None,
        };
        let requested = original.edit("rust", Some(server.clone())).unwrap();
        let mut reviewed = requested.clone();
        reviewed.validate_review(&requested).unwrap();
        let mut wrong = reviewed.clone();
        wrong.instance_id = "other".into();
        assert!(wrong.validate_review(&requested).is_err());
        wrong = reviewed.clone();
        wrong.expected_revision = "00000000-0000-4000-8000-000000000009".into();
        assert!(wrong.validate_review(&requested).is_err());
        reviewed.confirmed = true;
        let mut receipt = original.clone();
        receipt.revision = "00000000-0000-4000-8000-000000000002".into();
        receipt.servers.insert("rust".into(), server);
        receipt.enabled_languages.push("rust".into());
        reviewed.validate_receipt(&receipt).unwrap();
        receipt.revision = original.revision.clone();
        assert!(reviewed.validate_receipt(&receipt).is_err());
    }

    #[test]
    fn local_approval_refuses_modified_catalog_and_unattested_storage() {
        let mut value = snapshot();
        value.catalog[0].providers[0]
            .args
            .push("--unreviewed".into());
        assert!(value.validate("ws").is_err());
        let mut value = snapshot();
        value.storage_available = None;
        assert!(value.validate("ws").is_err());
        value.session_only = true;
        value.validate("ws").unwrap();
        value.storage_available = Some(false);
        assert!(value.edit("rust", None).is_err());
        value.enabled_languages.push("rust".into());
        assert!(value.validate("ws").is_err());
    }
}
