//! Content filters only narrow the existing authorized ignore walk.
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde_json::{Value, json};

use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_GLOB_UNITS: usize = 1024;
const MAX_GLOBS: usize = 32;

#[derive(Clone, Default)]
pub(super) struct SearchOptions {
    pub(super) regex: bool,
    pub(super) whole_word: bool,
    include: String,
    exclude: String,
}

fn invalid(message: &'static str) -> HostError {
    HostError::conflict("workspace_content_pattern_invalid", message, json!({}))
}

impl SearchOptions {
    pub(super) fn from_payload(payload: &Value) -> HostResult<Self> {
        let Some(options) = payload.get("options") else { return Ok(Self::default()); };
        let object = options.as_object().ok_or_else(|| HostError::format("Invalid content search options"))?;
        if object.len() != 4 {
            return Err(HostError::format("Invalid content search options"));
        }
        let boolean = |key: &str| object.get(key).and_then(Value::as_bool)
            .ok_or_else(|| HostError::format("Invalid content search option"));
        let string = |key: &str| object.get(key).and_then(Value::as_str)
            .ok_or_else(|| HostError::format("Invalid content path filter"));
        Ok(Self {
            regex: boolean("regex")?,
            whole_word: boolean("wholeWord")?,
            include: string("include")?.to_owned(),
            exclude: string("exclude")?.to_owned(),
        })
    }

    pub(super) fn echo(&self) -> Value {
        json!({"regex": self.regex, "wholeWord": self.whole_word,
            "include": self.include, "exclude": self.exclude})
    }

    pub(super) fn compile_paths(&self) -> HostResult<PathFilters> {
        Ok(PathFilters { include: compile_globs(&self.include)?,
            exclude: compile_globs(&self.exclude)? })
    }
}

pub(super) struct PathFilters {
    include: Option<GlobSet>,
    exclude: Option<GlobSet>,
}

impl PathFilters {
    pub(super) fn allows(&self, path: &str) -> bool {
        self.include.as_ref().is_none_or(|set| set.is_match(path))
            && !self.exclude.as_ref().is_some_and(|set| set.is_match(path))
    }
}

fn compile_globs(value: &str) -> HostResult<Option<GlobSet>> {
    if value.encode_utf16().count() > MAX_GLOB_UNITS || value.chars().any(char::is_control) {
        return Err(invalid("Path filters must be single-line and at most 1024 UTF-16 units"));
    }
    // Match the desktop comma-separated glob syntax, including escaped commas.
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&',') {
            chars.next();
            current.push(',');
        } else if ch == ',' {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    parts.push(current);
    let mut builder = GlobSetBuilder::new();
    let mut count = 0;
    for part in parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()) {
        count += 1;
        let normalized = part.replace('\\', "/");
        if count > MAX_GLOBS || normalized.starts_with('/') || normalized.contains(':')
            || normalized.split('/').any(|segment| segment == "..") {
            return Err(invalid("Use at most 32 workspace-relative path patterns"));
        }
        for glob in std::iter::once(normalized.clone())
            .chain((!normalized.contains('/')).then(|| format!("**/{normalized}"))) {
            builder.add(Glob::new(&glob).map_err(|_| invalid("Invalid path glob"))?);
        }
    }
    if count == 0 { return Ok(None); }
    builder.build().map(Some).map_err(|_| invalid("Path glob set is too complex"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_options_match_desktop_globs_and_exclude_precedence() {
        let options = SearchOptions { include: "*.rs, src/*.dart, name\\,with-comma.txt".into(),
            exclude: "**/generated/**,skip.rs".into(), ..Default::default() };
        let filters = options.compile_paths().unwrap();
        for allowed in ["lib.rs", "nested/file.rs", "src/ui.dart", "name,with-comma.txt"] {
            assert!(filters.allows(allowed), "{allowed}");
        }
        for denied in ["ui.dart", "doc.txt", "generated/nested/file.rs", "nested/skip.rs"] {
            assert!(!filters.allows(denied), "{denied}");
        }
        for invalid in ["/root/**", "../*", "C:\\*", "[", "line\nbreak"] {
            assert!(compile_globs(invalid).is_err(), "{invalid}");
        }
        assert!(compile_globs(&"x,".repeat(33)).is_err());
        assert!(SearchOptions::from_payload(&json!({"options":{"regex":true}})).is_err());
        assert!(SearchOptions::from_payload(&json!({"options":{"regex":"true","wholeWord":false,"include":"","exclude":""}})).is_err());
        assert!(!SearchOptions::from_payload(&json!({})).unwrap().regex);
    }
}
