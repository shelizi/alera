//! An explicit, one-way, read-only import preview of Classic's local
//! editor.languageIntelligence settings. Never write Classic's database,
//! copy other settings, execute detected commands, or persist approvals.
use crate::native_language_providers::{
    activation_for, Activation, LocalLanguageServer, LANGUAGES,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io,
    path::{Component, Path, PathBuf},
    time::Duration,
};

const MAX_SETTINGS_BYTES: usize = 1024 * 1024;
const MAX_LANGUAGES: usize = 64;
const DATABASE_NAME: &str = "alera.sqlite";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportDisposition {
    Review,
    AlreadyConfigured,
    Disabled,
    UnsupportedArguments,
    Invalid,
}

impl ImportDisposition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Review => "Review to enable",
            Self::AlreadyConfigured => "Keep existing GPUI setting",
            Self::Disabled => "Disabled in Classic",
            Self::UnsupportedArguments => "Custom arguments require manual setup",
            Self::Invalid => "Unsupported or invalid Classic setting",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportEntry {
    pub language: &'static str,
    pub provider_id: Option<&'static str>,
    /// Suggested executable only; never an authorization. A Classic
    /// wrapper/relative path is displayed, but not copied into the draft.
    pub classic_path: Option<String>,
    pub reviewed_candidate: Option<LocalLanguageServer>,
    pub disposition: ImportDisposition,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportPreview {
    pub entries: Vec<ImportEntry>,
    pub unknown_languages: usize,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn database_error(_: rusqlite::Error) -> io::Error {
    // Do not expose SQLite errors which may contain arbitrary private data
    // or paths. The caller can retry if Classic is busy.
    io::Error::other(
        "Cannot read Classic settings database; check the path or close Classic and retry",
    )
}

fn absolute_local(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Only suggest the ordinary stable Classic support location. No directory
/// traversal and no fallback to arbitrary preview/dev databases. A user
/// with a custom support directory can select its exact file instead.
pub fn default_classic_database() -> Option<PathBuf> {
    #[cfg(windows)]
    let path = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("dev.leynier")
        .join("Alera")
        .join(DATABASE_NAME);
    #[cfg(target_os = "macos")]
    let path = PathBuf::from(std::env::var_os("HOME")?)
        .join("Library/Application Support/dev.leynier.alera")
        .join(DATABASE_NAME);
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let path = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?
        .join("dev.leynier.alera")
        .join(DATABASE_NAME);
    absolute_local(&path).then_some(path)
}

/// Project only the one explicitly requested field. The fixed SELECT
/// uses a bounded BLOB length check and never returns other settings to UI.
/// Read-only WAL mode sees Classic's latest committed transaction.
pub fn read_classic_language_preview(
    path: &Path,
    native: &BTreeMap<String, LocalLanguageServer>,
) -> io::Result<ImportPreview> {
    if !absolute_local(path)
        || path
            .file_name()
            .and_then(|name| name.to_str())
            .is_none_or(|name| !name.eq_ignore_ascii_case(DATABASE_NAME))
    {
        return Err(invalid(
            "Choose the absolute local Classic alera.sqlite file",
        ));
    }
    let path = dunce::canonicalize(path)?;
    if !absolute_local(&path) || !path.is_file() {
        return Err(invalid("Classic settings database must be a local file"));
    }
    let connection = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(database_error)?;
    connection
        .busy_timeout(Duration::from_millis(400))
        .map_err(database_error)?;
    connection
        .execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .map_err(database_error)?;
    // Do not query a view/virtual table masquerading as the settings table.
    let kind: Option<String> = connection.query_row(
        "SELECT type FROM pragma_table_list WHERE schema = 'main' AND name = 'app_settings_table'",
        [],|row|row.get(0)).optional().map_err(database_error)?;
    if kind.as_deref() != Some("table") {
        return Err(invalid("Classic settings table was not found"));
    }
    let projection: Option<(i64, Option<String>)> = connection.query_row(
        "SELECT CASE WHEN typeof(data_json) != 'text' OR length(CAST(data_json AS BLOB)) > ?1 THEN 0 WHEN NOT json_valid(data_json) THEN 0 WHEN json_type(data_json) != 'object' THEN 0 ELSE 1 END, CASE WHEN typeof(data_json) = 'text' AND length(CAST(data_json AS BLOB)) <= ?1 THEN CASE WHEN json_valid(data_json) THEN json_extract(data_json, '$.editor.languageIntelligence') ELSE NULL END ELSE NULL END FROM main.app_settings_table WHERE id = 1",
        [MAX_SETTINGS_BYTES as i64],
        |row| Ok((row.get(0)?, row.get(1)?))).optional().map_err(database_error)?;
    if projection.as_ref().is_some_and(|(valid, _)| *valid != 1) {
        return Err(invalid(
            "Classic settings row is corrupt or exceeds import limit",
        ));
    }
    let Some(projection) = projection.and_then(|(_, projection)| projection) else {
        // No language settings in an older Classic build is normal; do
        // not fabricate defaults or turn anything on.
        return Ok(ImportPreview::default());
    };
    if projection.len() > MAX_SETTINGS_BYTES {
        return Err(invalid("Classic language settings exceed import limit"));
    }
    let local: Value = serde_json::from_str(&projection)
        .map_err(|_| invalid("Invalid Classic language settings"))?;
    preview_language_settings(&local, native)
}

fn preview_language_settings(
    local: &Value,
    native: &BTreeMap<String, LocalLanguageServer>,
) -> io::Result<ImportPreview> {
    if local.is_null() {
        return Ok(ImportPreview::default());
    }
    let map = local
        .as_object()
        .ok_or_else(|| invalid("Invalid Classic language settings"))?;
    let Some(languages) = map.get("languages") else {
        return Ok(ImportPreview::default());
    };
    let languages = languages
        .as_object()
        .filter(|entries| entries.len() <= MAX_LANGUAGES)
        .ok_or_else(|| invalid("Invalid or oversized Classic language list"))?;
    let mut preview = ImportPreview {
        entries: Vec::new(),
        unknown_languages: languages
            .keys()
            .filter(|key| {
                !LANGUAGES
                    .iter()
                    .any(|language| language.settings_id == key.as_str())
            })
            .count(),
    };
    for language in LANGUAGES {
        let Some(setting) = languages.get(language.settings_id) else {
            continue;
        };
        let mut entry = ImportEntry {
            language: language.settings_id,
            provider_id: None,
            classic_path: None,
            reviewed_candidate: None,
            disposition: ImportDisposition::Invalid,
        };
        match activation_for(language, local) {
            Ok(Activation::Disabled) => entry.disposition = ImportDisposition::Disabled,
            Ok(Activation::Enabled { provider, .. }) => {
                entry.provider_id = Some(provider.id);
                // Reject arguments rather than silently changing the
                // command semantics. The user may still configure by hand.
                let custom_args = setting
                    .get("extraArgs")
                    .and_then(Value::as_array)
                    .is_some_and(|args| !args.is_empty());
                if native.contains_key(language.settings_id) {
                    entry.disposition = ImportDisposition::AlreadyConfigured;
                } else if custom_args {
                    entry.disposition = ImportDisposition::UnsupportedArguments;
                } else {
                    entry.disposition = ImportDisposition::Review;
                    entry.classic_path = setting
                        .get("executablePath")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|path| {
                            !path.is_empty()
                                && path.len() <= 1024
                                && !path.chars().any(char::is_control)
                        })
                        .map(str::to_owned);
                    if let Some(path) = entry.classic_path.as_ref() {
                        let candidate = LocalLanguageServer {
                            node_entrypoint: None,
                            provider_id: provider.id.into(),
                            executable: path.clone(),
                        };
                        if candidate.valid_shape(language.settings_id) {
                            entry.reviewed_candidate = Some(candidate);
                        }
                    }
                }
            }
            Err(_) => {}
        }
        preview.entries.push(entry);
    }
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn classic_fixture(path: &Path, settings: &Value) -> Connection {
        let db = Connection::open(path).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE app_settings_table(id INTEGER PRIMARY KEY, data_json TEXT NOT NULL); CREATE TABLE unrelated_secret(data TEXT); INSERT INTO unrelated_secret VALUES('private fixture');").unwrap();
        db.execute(
            "INSERT INTO app_settings_table(id,data_json) VALUES(1,?1)",
            [settings.to_string()],
        )
        .unwrap();
        db
    }

    #[test]
    fn lsp_classic_import_reads_committed_wal_without_overwriting_or_enabling() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DATABASE_NAME);
        let exe = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let classic = json!({"editor":{"languageIntelligence":{"languages":{
            "go":{"enabled":true,"semanticProviderId":"go.gopls","executablePath":exe},
            "rust":{"enabled":true},
            "python":{"enabled":true,"semanticProviderId":"python.ty","extraArgs":["--custom"]},
            "dart":{"enabled":false},
            "php":{"enabled":true,"semanticProviderId":"go.gopls"},
            "future":{"enabled":true}
        }}},"unrelated":"never import me"});
        let db = classic_fixture(&path, &classic);
        let before = std::fs::read(&path).unwrap();
        let native = BTreeMap::from([(
            "rust".into(),
            LocalLanguageServer {
                node_entrypoint: None,
                provider_id: "rust.rust-analyzer".into(),
                executable: exe.clone(),
            },
        )]);
        let preview = read_classic_language_preview(&path, &native).unwrap();
        assert_eq!(preview.unknown_languages, 1);
        let row = |name: &str| {
            preview
                .entries
                .iter()
                .find(|entry| entry.language == name)
                .unwrap()
        };
        assert_eq!(row("go").disposition, ImportDisposition::Review);
        assert_eq!(
            row("go").reviewed_candidate.as_ref().unwrap().executable,
            exe
        );
        assert_eq!(
            row("rust").disposition,
            ImportDisposition::AlreadyConfigured
        );
        assert!(row("rust").reviewed_candidate.is_none());
        assert_eq!(
            row("python").disposition,
            ImportDisposition::UnsupportedArguments
        );
        assert_eq!(row("dart").disposition, ImportDisposition::Disabled);
        assert_eq!(row("php").disposition, ImportDisposition::Invalid);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(
            db.query_row(
                "SELECT data_json FROM app_settings_table WHERE id=1",
                [],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
            classic.to_string()
        );
        assert_eq!(native.len(), 1);
        // The importer observes a new committed WAL value, not just the
        // checkpointed .sqlite bytes.
        db.execute(
            "UPDATE app_settings_table SET data_json=?1 WHERE id=1",
            [
                json!({"editor":{"languageIntelligence":{"languages":{"go":{"enabled":false}}}}})
                    .to_string(),
            ],
        )
        .unwrap();
        assert_eq!(
            read_classic_language_preview(&path, &native)
                .unwrap()
                .entries[0]
                .disposition,
            ImportDisposition::Disabled
        );
    }

    #[test]
    fn lsp_classic_import_missing_corrupt_or_unsafe_values_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join(DATABASE_NAME);
        assert!(read_classic_language_preview(&missing, &BTreeMap::new()).is_err());
        assert!(!missing.exists());
        assert!(
            read_classic_language_preview(Path::new("alera.sqlite"), &BTreeMap::new()).is_err()
        );
        let db = classic_fixture(
            &missing,
            &json!({"editor":{"languageIntelligence":{"languages":{
                "go":{"enabled":true,"executablePath":"relative/gopls.exe"}
            }}}}),
        );
        let preview = read_classic_language_preview(&missing, &BTreeMap::new()).unwrap();
        assert_eq!(preview.entries[0].disposition, ImportDisposition::Review);
        assert!(preview.entries[0].reviewed_candidate.is_none());
        db.execute("UPDATE app_settings_table SET data_json='corrupt'", [])
            .unwrap();
        assert!(read_classic_language_preview(&missing, &BTreeMap::new()).is_err());
        db.execute(
            "UPDATE app_settings_table SET data_json=?1",
            [json!({"editor":{"languageIntelligence":{"languages":"not a map"}}}).to_string()],
        )
        .unwrap();
        assert!(read_classic_language_preview(&missing, &BTreeMap::new()).is_err());
    }

    #[test]
    fn lsp_classic_import_refuses_non_classic_schema_and_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DATABASE_NAME);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE VIEW app_settings_table AS SELECT 1 AS id, '{}' AS data_json")
            .unwrap();
        assert!(read_classic_language_preview(&path, &BTreeMap::new()).is_err());
        db.execute_batch("DROP VIEW app_settings_table; CREATE TABLE app_settings_table(id INTEGER PRIMARY KEY,data_json TEXT NOT NULL);").unwrap();
        db.execute(
            "INSERT INTO app_settings_table VALUES(1,?1)",
            [json!({"unrelated":"x".repeat(MAX_SETTINGS_BYTES)}).to_string()],
        )
        .unwrap();
        assert!(read_classic_language_preview(&path, &BTreeMap::new()).is_err());
    }
}
