//! Text from Agents and pull requests that can be selected and copied. A long
//! one shows its beginning until it is asked for, which also keeps a long list
//! cheap to lay out.
use super::*;
use gpui_kit::base::SelectableText;
use gpui_kit::component::text::TextView;

const FOLDED_LINES: usize = 12;
const FOLDED_CHARS: usize = 800;

/// The beginning of `text`, when it is long enough to be folded.
fn folded(text: &str) -> Option<&str> {
    let lines = text
        .match_indices('\n')
        .nth(FOLDED_LINES - 1)
        .map(|(at, _)| at);
    let chars = text.char_indices().nth(FOLDED_CHARS).map(|(at, _)| at);
    let end = match (lines, chars) {
        (Some(lines), Some(chars)) => lines.min(chars),
        (lines, chars) => lines.or(chars)?,
    };
    (!text[end..].trim().is_empty()).then(|| &text[..end])
}

/// Only web pages are opened from words someone else wrote, as in Classic.
fn is_page_link(url: &str) -> bool {
    let url = url.trim().to_ascii_lowercase();
    ["https://", "http://"]
        .iter()
        .filter_map(|scheme| url.strip_prefix(scheme))
        .any(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

/// Classic loads pictures of a pull request over HTTPS only.
fn picture(url: &str) -> gpui::ImageSource {
    if url.to_ascii_lowercase().starts_with("https://") {
        return gpui::SharedUri::from(url.to_owned()).into();
    }
    gpui::ImageSource::Custom(std::sync::Arc::new(|_, _| None))
}

impl Workbench {
    /// What of `text` is shown under `key`, and whether it is open when it can
    /// be folded at all.
    fn long_text(&self, key: &str, text: &str) -> (String, Option<bool>) {
        match folded(text) {
            None => (text.to_owned(), None),
            Some(_) if self.open_long_texts.contains(key) => (text.to_owned(), Some(true)),
            Some(start) => (format!("{start} …"), Some(false)),
        }
    }

    fn long_text_toggle(
        &self,
        key: String,
        open: bool,
        changed: impl Fn(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = if open { "Show Less" } else { "Show More" };
        div().flex().child(
            native_components::compact_action(
                gpui::SharedString::from(format!("{key}-fold")),
                tr(self.settings_menu_locale, label),
                true,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                if !view.open_long_texts.remove(&key) {
                    view.open_long_texts.insert(key.clone());
                }
                changed(view);
                cx.notify();
            })),
        )
    }

    /// Plain text. `changed` runs after it was opened or folded, for a list
    /// that has to measure its row again.
    pub(super) fn selectable_long_text(
        &self,
        key: String,
        text: &str,
        changed: impl Fn(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (shown, open) = self.long_text(&key, text);
        let words = SelectableText::new(gpui::SharedString::from(key.clone()), shown);
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().w_full().min_w_0().child(words))
            .children(open.map(|open| self.long_text_toggle(key, open, changed, cx)))
    }

    /// Markdown written outside Alera.
    pub(super) fn markdown_long_text(
        &self,
        key: String,
        text: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (shown, open) = self.long_text(&key, text);
        let words = TextView::markdown(gpui::SharedString::from(key.clone()), shown)
            .selectable(true)
            .image_source(|url: &gpui::SharedUri| picture(&url.to_string()))
            .on_link_click(|url, _, _, cx| {
                if is_page_link(url) {
                    cx.open_url(url);
                }
            });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().w_full().min_w_0().child(words))
            .children(open.map(|open| self.long_text_toggle(key, open, |_| {}, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_long_text_is_folded_and_never_inside_a_character() {
        assert_eq!(folded("short\ntext"), None);
        let lines = "line\n".repeat(30);
        assert_eq!(folded(&lines).unwrap().lines().count(), FOLDED_LINES);
        let wide = "字".repeat(FOLDED_CHARS + 5);
        assert_eq!(folded(&wide).unwrap().chars().count(), FOLDED_CHARS);
        // Nothing but line breaks follows, so there is nothing to open.
        assert_eq!(folded(&"line\n".repeat(FOLDED_LINES)), None);
    }

    #[test]
    fn only_web_pages_are_opened() {
        assert!(is_page_link("https://example.com/a"));
        assert!(is_page_link("HTTP://example.com"));
        for url in [
            "file:///c:/x",
            "javascript:alert(1)",
            "mailto:a@b.c",
            "https://",
            "https:///x",
            "a.md",
        ] {
            assert!(!is_page_link(url), "{url}");
        }
    }
}
