//! Classic-compatible provider inventory. This module only interprets local
//! activation metadata. It never discovers, installs or launches a command.
//! Classic's languageIntelligence is excluded from portable settings, and
//! executable paths and additional arguments must remain local and reviewed.
use std::{io, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provider {
    pub id: &'static str,
    pub program: &'static str,
    pub default_args: &'static [&'static str],
}

const RUST: &[Provider] = &[Provider {
    id: "rust.rust-analyzer",
    program: "rust-analyzer",
    default_args: &[],
}];
const GO: &[Provider] = &[Provider {
    id: "go.gopls",
    program: "gopls",
    default_args: &["serve"],
}];
const DART: &[Provider] = &[Provider {
    id: "dart.analysis-server",
    program: "dart",
    default_args: &["language-server", "--protocol=lsp"],
}];
const CSHARP: &[Provider] = &[Provider {
    id: "csharp.csharp-ls",
    program: "csharp-ls",
    default_args: &[],
}];
const JS_TS: &[Provider] = &[Provider {
    id: "typescript-javascript.typescript-language-server",
    program: "typescript-language-server",
    default_args: &["--stdio"],
}];
const PYTHON: &[Provider] = &[
    Provider {
        id: "python.pyrefly",
        program: "pyrefly",
        default_args: &["lsp"],
    },
    Provider {
        id: "python.ty",
        program: "ty",
        default_args: &["server"],
    },
    Provider {
        id: "python.pyright",
        program: "pyright-langserver",
        default_args: &["--stdio"],
    },
];
const PHP: &[Provider] = &[
    Provider {
        id: "php.intelephense",
        program: "intelephense",
        default_args: &["--stdio"],
    },
    Provider {
        id: "php.phpactor",
        program: "phpactor",
        default_args: &["language-server"],
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub settings_id: &'static str,
    pub extensions: &'static [&'static str],
    /// Classic chooses the first provider by default.
    pub providers: &'static [Provider],
}

pub const LANGUAGES: &[Language] = &[
    Language {
        settings_id: "rust",
        extensions: &["rs"],
        providers: RUST,
    },
    Language {
        settings_id: "go",
        extensions: &["go"],
        providers: GO,
    },
    Language {
        settings_id: "dart",
        extensions: &["dart"],
        providers: DART,
    },
    Language {
        settings_id: "csharp",
        extensions: &["cs", "csx"],
        providers: CSHARP,
    },
    Language {
        settings_id: "typescript",
        extensions: &["ts", "tsx", "mts", "cts"],
        providers: JS_TS,
    },
    Language {
        settings_id: "javascript",
        extensions: &["js", "jsx", "mjs", "cjs"],
        providers: JS_TS,
    },
    Language {
        settings_id: "python",
        extensions: &["py", "pyw", "pyi"],
        providers: PYTHON,
    },
    Language {
        settings_id: "php",
        extensions: &["php", "phtml"],
        providers: PHP,
    },
];

pub fn language_for_path(path: &Path) -> Option<&'static Language> {
    let extension = path.extension()?.to_str()?;
    LANGUAGES.iter().find(|language| {
        language
            .extensions
            .iter()
            .any(|ext| ext.eq_ignore_ascii_case(extension))
    })
}

pub fn lsp_language_id(path: &Path) -> Option<&'static str> {
    let language = language_for_path(path)?;
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("tsx") {
        Some("typescriptreact")
    } else if extension.eq_ignore_ascii_case("jsx") {
        Some("javascriptreact")
    } else {
        Some(language.settings_id)
    }
}

/// A local-only, explicitly reviewed Native provider. A missing entry
/// means disabled. Arbitrary extra arguments and shell wrappers are not
/// supported by this first Native integration.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalLanguageServer {
    pub provider_id: String,
    pub executable: String,
    /// Exact reviewed npm package script; absent for direct executable launches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_entrypoint: Option<String>,
}

impl LocalLanguageServer {
    pub fn provider(&self, language: &str) -> Option<&'static Provider> {
        LANGUAGES
            .iter()
            .find(|item| item.settings_id == language)?
            .providers
            .iter()
            .find(|provider| provider.id == self.provider_id)
    }

    pub fn valid_shape(&self, language: &str) -> bool {
        self.provider(language).is_some()
            && !self.executable.is_empty()
            && self.executable.len() <= 1024
            && !self.executable.chars().any(char::is_control)
            && Path::new(&self.executable).is_absolute()
            && (!cfg!(windows)
                || Path::new(&self.executable)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")))
            && crate::native_language_npm::local_absolute(Path::new(&self.executable))
            && match self.node_entrypoint.as_deref() {
                None => !crate::native_language_npm::is_node_runtime(Path::new(&self.executable)),
                Some(script) => {
                    crate::native_language_npm::npm_provider(&self.provider_id).is_some()
                        && script.len() <= 1024
                        && !script.chars().any(char::is_control)
                        && crate::native_language_npm::is_node_runtime(Path::new(&self.executable))
                        && crate::native_language_npm::is_node_script(Path::new(script))
                }
            }
    }

    pub fn launch(
        &self,
        language: &str,
    ) -> io::Result<crate::native_language_server::ReviewedLaunch> {
        if !self.valid_shape(language) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose an existing absolute local language server executable",
            ));
        }
        let provider = self.provider(language).unwrap();
        let mut args: Vec<std::ffi::OsString> = provider
            .default_args
            .iter()
            .map(|arg| (*arg).into())
            .collect();
        let launch = if let Some(script) = self.node_entrypoint.as_deref() {
            let npm = crate::native_language_npm::npm_provider(provider.id).ok_or_else(invalid)?;
            let (node, entry) = crate::native_language_npm::reviewed_node_pair(
                Path::new(&self.executable),
                Path::new(script),
                npm,
            )?;
            args.insert(0, entry.into_os_string());
            crate::native_language_server::ReviewedLaunch::new(node, args)?.node_navigation()
        } else {
            crate::native_language_server::ReviewedLaunch::new(
                Path::new(&self.executable).to_path_buf(),
                args,
            )?
        };
        Ok(if provider.id == "rust.rust-analyzer" {
            launch.rust_navigation()
        } else {
            launch
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    Disabled,
    Enabled {
        provider: &'static Provider,
        /// No auto-launch for executable or argument overrides read from a
        /// settings file. Local UI must show and approve the exact command.
        requires_custom_review: bool,
    },
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid Classic language activation settings",
    )
}

/// Read Classic's local editor.languageIntelligence shape. Unknown language
/// entries are untouched; no new defaults are persisted. Disabled/absent
/// settings never start a language server.
pub fn activation_for(language: &Language, local: &serde_json::Value) -> io::Result<Activation> {
    if local.is_null() {
        return Ok(Activation::Disabled);
    }
    let map = local.as_object().ok_or_else(invalid)?;
    let Some(languages) = map.get("languages") else {
        return Ok(Activation::Disabled);
    };
    let languages = languages
        .as_object()
        .filter(|entries| entries.len() <= 64)
        .ok_or_else(invalid)?;
    let Some(settings) = languages.get(language.settings_id) else {
        return Ok(Activation::Disabled);
    };
    let settings = settings.as_object().ok_or_else(invalid)?;
    let enabled = settings
        .get("enabled")
        .map(|value| value.as_bool().ok_or_else(invalid))
        .transpose()?
        .unwrap_or(false);
    if !enabled {
        return Ok(Activation::Disabled);
    }
    let provider = match settings.get("semanticProviderId") {
        None | Some(serde_json::Value::Null) => language.providers.first(),
        Some(value) => {
            let id = value.as_str().ok_or_else(invalid)?;
            language.providers.iter().find(|provider| provider.id == id)
        }
    }
    .ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "Classic semantic provider is not supported by Native",
        )
    })?;
    let override_path = match settings.get("executablePath") {
        None | Some(serde_json::Value::Null) => false,
        Some(value) => !value
            .as_str()
            .filter(|path| path.len() <= 4096 && !path.contains('\0'))
            .ok_or_else(invalid)?
            .trim()
            .is_empty(),
    };
    let override_args = match settings.get("extraArgs") {
        None => false,
        Some(value) => {
            let args = value
                .as_array()
                .filter(|args| args.len() <= 32)
                .ok_or_else(invalid)?;
            if args.iter().any(|arg| {
                arg.as_str()
                    .is_none_or(|arg| arg.len() > 4096 || arg.contains('\0'))
            }) {
                return Err(invalid());
            }
            !args.is_empty()
        }
    };
    Ok(Activation::Enabled {
        provider,
        requires_custom_review: override_path || override_args,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lsp_classic_inventory_defaults_are_disabled_and_provider_ids_match() {
        assert_eq!(LANGUAGES.len(), 8);
        for language in LANGUAGES {
            assert_eq!(
                activation_for(language, &json!({})).unwrap(),
                Activation::Disabled
            );
            for extension in language.extensions {
                assert_eq!(
                    language_for_path(Path::new(&format!("test.{extension}"))),
                    Some(language)
                );
            }
        }
        let python = language_for_path(Path::new("test.PY")).unwrap();
        assert_eq!(
            activation_for(python, &json!({"languages":{"python":{"enabled":true}}})).unwrap(),
            Activation::Enabled {
                provider: &PYTHON[0],
                requires_custom_review: false
            }
        );
        let ty = activation_for(python,&json!({"languages":{"python":{"enabled":true,"semanticProviderId":"python.ty","executablePath":"C:/reviewed/ty.exe","extraArgs":["--flag"]}}})).unwrap();
        assert_eq!(
            ty,
            Activation::Enabled {
                provider: &PYTHON[1],
                requires_custom_review: true
            }
        );
        assert_eq!(PYTHON[1].default_args, &["server"]);
        assert_eq!(language_for_path(Path::new("test.txt")), None);
        assert_eq!(
            lsp_language_id(Path::new("test.tsx")),
            Some("typescriptreact")
        );
        assert_eq!(
            lsp_language_id(Path::new("test.jsx")),
            Some("javascriptreact")
        );
    }

    #[test]
    fn lsp_classic_inventory_rejects_malformed_and_cross_language_provider() {
        let rust = language_for_path(Path::new("main.rs")).unwrap();
        assert!(activation_for(
            rust,
            &json!({"languages":{"rust":{"enabled":true,"semanticProviderId":"python.ty"}}})
        )
        .is_err());
        assert!(activation_for(rust, &json!({"languages":{"rust":{"enabled":"yes"}}})).is_err());
        assert!(activation_for(
            rust,
            &json!({"languages":{"rust":{"enabled":true,"extraArgs":[null]}}})
        )
        .is_err());
        assert_eq!(
            activation_for(
                rust,
                &json!({"languages":{"rust":{"enabled":false,"executablePath":"unreviewed.exe"}}})
            )
            .unwrap(),
            Activation::Disabled
        );
    }
}
