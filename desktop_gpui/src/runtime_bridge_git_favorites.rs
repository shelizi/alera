//! Git favorites of a workspace or a directory.
use super::*;

impl RuntimeCliBridge {
    pub fn git_favorites_for_workspace(&self, root: &Path) -> io::Result<Value> {
        let root_str = root.to_str().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Workspace path is not valid UTF-8")
        })?;
        let response = self.rpc_json_with_fallback(
            "gitFavorites.forWorkspace",
            serde_json::json!({ "rootPath": root_str }),
            || {
                self.desktop_settings_command(&[
                    OsString::from("favorites-get"),
                    OsString::from("--root-path"),
                    root.as_os_str().to_owned(),
                ])
            },
        )?;
        validate_desktop_settings_response(Some("favorites-get"), &response)?;
        Ok(response)
    }

    /// Seed only when an old Native file *actually existed* for this root.
    /// The Host will never overwrite an existing Classic or GPUI scope.
    pub fn git_favorites_seed_native(&self, root: &Path, branches: &[String]) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("favorites-seed"),
            OsString::from("--root-path"),
            root.as_os_str().to_owned(),
            OsString::from("--branches"),
            OsString::from(serde_json::to_string(branches)?),
        ])
    }

    pub fn git_favorites_compare_and_set(
        &self,
        root: &Path,
        expected: &[String],
        value: &[String],
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("favorites-set"),
            OsString::from("--root-path"),
            root.as_os_str().to_owned(),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--value"),
            OsString::from(serde_json::to_string(value)?),
        ])
    }

    /// Separate verbs ensure an older Host cannot silently interpret a
    /// scoped request as the registered workspace's root scope.
    pub fn git_favorites_for_directory(
        &self,
        root: &Path,
        directory: &str,
    ) -> io::Result<WorkspaceGitFavorites> {
        let root_str = root.to_str().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Workspace path is not valid UTF-8")
        })?;
        let response = self.rpc_json_with_fallback(
            "gitFavorites.forDirectory",
            serde_json::json!({ "rootPath": root_str, "directory": directory }),
            || {
                self.desktop_settings_command(&[
                    OsString::from("favorites-scoped-get"),
                    OsString::from("--root-path"),
                    root.as_os_str().to_owned(),
                    OsString::from("--directory"),
                    OsString::from(directory),
                ])
            },
        )?;
        validate_desktop_settings_response(Some("favorites-scoped-get"), &response)?;
        parse_scoped_git_favorites(&response, directory)
    }

    pub fn git_favorites_cas_for_directory(
        &self,
        root: &Path,
        directory: &str,
        scope: &str,
        expected: &[String],
        value: &[String],
    ) -> io::Result<WorkspaceGitFavorites> {
        let response = self.desktop_settings_command(&[
            OsString::from("favorites-scoped-set"),
            OsString::from("--root-path"),
            root.as_os_str().to_owned(),
            OsString::from("--directory"),
            OsString::from(directory),
            OsString::from("--expected-scope"),
            OsString::from(scope),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--value"),
            OsString::from(serde_json::to_string(value)?),
        ])?;
        let parsed = parse_scoped_git_favorites(&response, directory)?;
        if parsed.scope_key != scope || parsed.branches != value {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Scoped favorites readback changed",
            ));
        }
        Ok(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_favorites_reply_rejects_malformed_scopes_and_ambiguous_lists() {
        use serde_json::json;
        let valid = json!({"scopeKey":"[\"p\",null]","branches":["main","refs/remotes/origin/main"],"present":true});
        let parsed = parse_workspace_git_favorites(&valid).unwrap();
        assert_eq!(parsed.scope_key, "[\"p\",null]");
        assert_eq!(parsed.branches, ["main", "refs/remotes/origin/main"]);
        for scope in ["p", "[\"p\",\"nested\"]", "[\"p\", null]", "[\"\",null]"] {
            assert!(
                parse_workspace_git_favorites(&json!({"scopeKey":scope,"branches":[]})).is_err()
            );
        }
        for branches in [
            json!(["main", "main"]),
            json!([""]),
            json!(["-bad"]),
            json!([3]),
            json!((0..81).map(|i| format!("branch-{i}")).collect::<Vec<_>>()),
        ] {
            assert!(parse_workspace_git_favorites(
                &json!({"scopeKey":"[\"p\",null]","branches":branches})
            )
            .is_err());
        }
    }

    #[test]
    fn scoped_favorites_reply_must_contain_exact_requested_directory() {
        let response =
            serde_json::json!({"scopeKey":"[\"p\",\"nested/repo\"]","branches":["topic"]});
        let parsed = parse_scoped_git_favorites(&response, "nested/repo/src").unwrap();
        assert_eq!(parsed.relative_root.as_deref(), Some("nested/repo"));
        assert!(parse_scoped_git_favorites(&response, "nested/repo").is_ok());
        for path in [
            "nested/repo2",
            "nested",
            "../nested/repo",
            "nested/repo/../repo",
            "nested\\repo",
        ] {
            assert!(parse_scoped_git_favorites(&response, path).is_err());
        }
        assert!(parse_workspace_git_favorites(&response).is_err());
        assert!(parse_scoped_git_favorites(
            &serde_json::json!({"scopeKey":"[\"p\",null]","branches":["main"]}),
            "src"
        )
        .is_ok());
    }
}
