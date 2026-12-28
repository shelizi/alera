//! Translation of finished sentences: statuses and labels that already carry
//! names, counts or reasons. `tr` needs the exact source text, so these are
//! matched against the templates of `locales/message_templates.yml`.

use super::{tr, UiLocale};
use std::{cell::RefCell, collections::HashMap, sync::OnceLock};

const TEMPLATE_SOURCE: &str = include_str!("../../locales/message_templates.yml");
const CACHE_LIMIT: usize = 512;
/// Placeholders that carry another message, not a name.
const REASONS: [&str; 13] = [
    "error", "reason", "detail", "guidance", "status", "message", "kind", "operation", "what",
    "state_label", "default_note", "policy_note", "RECOVERY_PLAINTEXT_NOTICE",
];

struct Template {
    key: String,
    /// Fixed text around the placeholders, always one more than `names`.
    fixed: Vec<String>,
    names: Vec<String>,
}

impl Template {
    fn parse(key: String) -> Option<Self> {
        let (mut fixed, mut names, mut rest) = (Vec::new(), Vec::new(), key.as_str());
        while let Some((before, after)) = rest.split_once('{') {
            let (name, after) = after.split_once('}')?;
            fixed.push(before.to_owned());
            names.push(name.to_owned());
            rest = after;
        }
        fixed.push(rest.to_owned());
        Some(Self { key, fixed, names })
    }

    fn weight(&self) -> usize {
        self.fixed.iter().map(String::len).sum()
    }

    fn values<'a>(&self, message: &'a str) -> Option<Vec<&'a str>> {
        let (first, others) = self.fixed.split_first()?;
        let (last, middle) = others.split_last()?;
        let mut rest = message.strip_prefix(first.as_str())?.strip_suffix(last.as_str())?;
        let mut values = Vec::with_capacity(self.names.len());
        for piece in middle {
            let (value, after) = rest.split_once(piece.as_str())?;
            values.push(value);
            rest = after;
        }
        values.push(rest);
        Some(values)
    }

    /// `… failed: {0}` ends with a reason even when it has no such name.
    fn carries_reason(&self, index: usize) -> bool {
        REASONS.contains(&self.names[index].as_str())
            || (index + 1 == self.names.len()
                && self.fixed[index + 1].is_empty()
                && self.fixed[index].ends_with(": "))
    }
}

/// The keys of a catalog are written as JSON strings, one per line.
fn catalog_keys(source: &str) -> impl Iterator<Item = String> + '_ {
    source
        .lines()
        .filter(|line| line.starts_with('"'))
        .filter_map(|line| serde_json::from_str(line.strip_suffix(':')?).ok())
}

fn templates() -> &'static [Template] {
    static TEMPLATES: OnceLock<Vec<Template>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let mut templates: Vec<_> =
            catalog_keys(TEMPLATE_SOURCE).filter_map(Template::parse).collect();
        // The most specific sentence wins.
        templates.sort_by_key(|template| std::cmp::Reverse(template.weight()));
        templates
    })
}

/// Translate a finished sentence. Unknown text comes back unchanged, so names
/// and reasons reported by the system stay readable.
pub fn tr_message(locale: UiLocale, message: &str) -> String {
    if locale == UiLocale::English || message.is_empty() {
        return message.to_owned();
    }
    // Views ask again on every frame.
    thread_local! {
        static CACHE: RefCell<HashMap<(UiLocale, String), String>> = RefCell::default();
    }
    CACHE.with_borrow_mut(|cache| {
        let key = (locale, message.to_owned());
        if let Some(known) = cache.get(&key) {
            return known.clone();
        }
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        let translated = translate(locale, message);
        cache.insert(key, translated.clone());
        translated
    })
}

fn translate(locale: UiLocale, message: &str) -> String {
    if let Some(known) = translate_known(locale, message) {
        return known;
    }
    if message.contains(" · ") {
        return message
            .split(" · ")
            .map(|part| translate(locale, part))
            .collect::<Vec<_>>()
            .join(" · ");
    }
    match message.split_once(": ") {
        Some((prefix, detail)) => format!(
            "{}: {}",
            tr(locale, prefix),
            translate_known(locale, detail).unwrap_or_else(|| detail.to_owned()),
        ),
        None => message.to_owned(),
    }
}

fn translate_known(locale: UiLocale, message: &str) -> Option<String> {
    let exact = tr(locale, message);
    if exact != message {
        return Some(exact);
    }
    templates().iter().find_map(|template| {
        let values = template.values(message)?;
        let translated = tr(locale, &template.key);
        // One pass, so braces inside a value are never filled in.
        let mut out = String::with_capacity(translated.len() + message.len());
        let mut rest = translated.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            let (name, after) = after.split_once('}')?;
            out.push_str(before);
            let index = template.names.iter().position(|known| known == name)?;
            if template.carries_reason(index) {
                out.push_str(&translate(locale, values[index]));
            } else {
                out.push_str(values[index]);
            }
            rest = after;
        }
        out.push_str(rest);
        Some(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHERS: [UiLocale; 3] =
        [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese];

    #[test]
    fn every_template_is_found_again_in_every_language() {
        assert!(templates().len() > 200);
        for template in templates() {
            assert!(
                template.fixed.concat().chars().filter(|ch| ch.is_alphabetic()).count() >= 3,
                "{} would match almost anything", template.key,
            );
            let message = template.names.iter().fold(template.key.clone(), |text, name| {
                text.replacen(&format!("{{{name}}}"), "x1", 1)
            });
            for locale in OTHERS {
                let translated = tr_message(locale, &message);
                assert_ne!(translated, message, "{locale:?}");
                assert!(!translated.contains('{'), "{locale:?} {}: {translated}", template.key);
            }
        }
    }

    #[test]
    fn names_and_reasons_survive_inside_a_translated_sentence() {
        let locale = UiLocale::TraditionalChinese;
        let shown = tr_message(locale, "Archive refused: {odd} C:\\x");
        assert!(shown.ends_with("{odd} C:\\x") && !shown.contains("refused"), "{shown}");
        assert_eq!(tr_message(locale, "feat/some-branch"), "feat/some-branch");
        assert_eq!(
            tr_message(locale, "Worktree removal refused: Classic Host refused clean Worktree removal: Workspace path is a symlink"),
            "無法移除 Worktree：Host 拒絕移除 Worktree：工作區路徑是符號連結",
        );
        assert_eq!(tr_message(UiLocale::English, "Archive refused: x"), "Archive refused: x");
    }
}
