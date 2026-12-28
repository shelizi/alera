//! Labelled inputs, pickers and prompt checks shared by the Automation views.
use super::*;
use alera_gpui_desktop::visual_tokens::FAINT;

/// Variables the Host can fill in, as Classic lists them.
const PROMPT_VARIABLES: [&str; 11] = [
    "automation.id",
    "automation.name",
    "automation.slug",
    "run.id",
    "run.number",
    "run.scheduledAt",
    "workspace.id",
    "workspace.name",
    "workspace.path",
    "project.id",
    "project.name",
];

/// Split a prompt into literal text and trimmed variable names.
fn prompt_parts(template: &str) -> Result<Vec<Result<&str, &str>>, &'static str> {
    let mut parts = Vec::new();
    let mut rest = template;
    loop {
        let Some(start) = rest.find("{{") else {
            if rest.contains("}}") {
                return Err("Prompt template contains an unmatched closing delimiter.");
            }
            parts.push(Ok(rest));
            return Ok(parts);
        };
        let Some(length) = rest[start + 2..].find("}}") else {
            return Err("Prompt template contains an unterminated variable.");
        };
        parts.push(Ok(&rest[..start]));
        parts.push(Err(rest[start + 2..start + 2 + length].trim()));
        rest = &rest[start + 4 + length..];
    }
}

pub(super) fn prompt_template_error(locale: UiLocale, template: &str) -> Option<String> {
    match prompt_parts(template) {
        Err(message) => Some(tr(locale, message)),
        Ok(parts) => parts
            .into_iter()
            .filter_map(Result::err)
            .find(|name| !PROMPT_VARIABLES.contains(name))
            .map(|name| format!("{}: {{{{{name}}}}}", tr(locale, "Unknown prompt variable"))),
    }
}

/// Known values are filled in, values that exist only during a run stay named.
pub(super) fn prompt_preview(locale: UiLocale, definition: &Value, id: &str) -> String {
    let template = definition["promptTemplate"].as_str().unwrap_or_default();
    if let Some(error) = prompt_template_error(locale, template) {
        return error;
    }
    prompt_parts(template)
        .unwrap_or_default()
        .into_iter()
        .map(|part| match part {
            Ok(text) => text.to_owned(),
            Err("automation.id") => id.to_owned(),
            Err("automation.name") => definition["name"].as_str().unwrap_or_default().to_owned(),
            Err("automation.slug") => definition["slug"].as_str().unwrap_or_default().to_owned(),
            Err(name) => format!("<{name}>"),
        })
        .collect()
}

pub(super) fn labelled(label: impl Into<gpui::SharedString>, field: impl IntoElement) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_xs().text_color(rgb(MUTED)).child(label.into()))
        .child(field)
}

pub(super) struct PickerOption {
    pub(super) id: String,
    pub(super) label: String,
}

impl PickerOption {
    pub(super) fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self { id: id.into(), label: label.into() }
    }
}

type Pick = Rc<dyn Fn(&mut Workbench, String, &mut Context<Workbench>)>;

/// A form dropdown. A value that is missing from the options stays visible by
/// its id, so an old reference is never silently replaced.
pub(super) fn picker(
    id: impl Into<String>,
    placeholder: String,
    options: Vec<PickerOption>,
    selected: &str,
    enabled: bool,
    pick: Pick,
    cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let id = id.into();
    let current = options.iter().find(|option| option.id == selected);
    let (text, known) = match current {
        Some(option) => (option.label.clone(), true),
        None if selected.is_empty() => (placeholder, false),
        None => (selected.to_owned(), true),
    };
    let owner = cx.entity().downgrade();
    let selected = selected.to_owned();
    let options = Rc::new(options);
    Button::new(gpui::SharedString::from(id))
        .outline()
        .w_full()
        .min_w_0()
        .disabled(!enabled)
        .accessibility_label(text.clone())
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(rgb(if known { TEXT } else { MUTED }))
                        .child(text),
                )
                .child(icon(UiIcon::ChevronDown, 14.0, FAINT)),
        )
        .dropdown_menu(move |menu, _, _| {
            options.iter().fold(
                menu.scrollable(true).max_h(px(320.0)),
                |menu, option| {
                    let (owner, pick, value) = (owner.clone(), pick.clone(), option.id.clone());
                    menu.item(
                        PopupMenuItem::new(option.label.clone())
                            .checked(option.id == selected)
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |view, cx| pick(view, value.clone(), cx));
                            }),
                    )
                },
            )
        })
        .into_any_element()
}

/// Classic's switch row: the text on the left, the switch at the far edge.
pub(super) fn switch_row(
    id: impl Into<gpui::ElementId>,
    title: String,
    description: Option<String>,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&mut Workbench, bool, &mut Context<Workbench>) + 'static,
    cx: &mut Context<Workbench>,
) -> gpui::Div {
    let locale = crate::native_ui_language::ui_locale(cx);
    div()
        .w_full()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_sm().text_color(rgb(TEXT)).child(tr_message(locale, &title)))
                .children(description.map(|text| div().text_xs().text_color(rgb(MUTED)).child(text))),
        )
        .child(
            Switch::new(id)
                .checked(checked)
                .disabled(!enabled)
                .on_change(cx.listener(move |view, checked, _, cx| on_change(view, *checked, cx))),
        )
}

pub(super) fn empty_state(
    glyph: UiIcon,
    title: String,
    message: String,
    action: Option<gpui::AnyElement>,
) -> gpui::Div {
    div()
        .size_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .child(icon(glyph, 28.0, FAINT))
        .child(div().mt_1().text_center().font_weight(gpui::FontWeight::MEDIUM).child(title))
        .child(div().max_w(px(520.0)).text_center().text_sm().text_color(rgb(MUTED)).child(message))
        .children(action.map(|action| div().mt_2().child(action)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_preview_fills_known_values_and_names_run_values() {
        let definition = json!({"name":"Daily","slug":"daily",
            "promptTemplate":"Run {{ automation.name }} ({{automation.slug}}) #{{run.number}}"});
        assert_eq!(
            prompt_preview(UiLocale::English, &definition, "id-1"),
            "Run Daily (daily) #<run.number>"
        );
    }

    #[test]
    fn prompt_template_reports_the_same_mistakes_as_classic() {
        let error = |text: &str| prompt_template_error(UiLocale::English, text);
        assert_eq!(error("plain {text}"), None);
        assert_eq!(error("{{workspace.path}}"), None);
        assert_eq!(error("{{nope}}").as_deref(), Some("Unknown prompt variable: {{nope}}"));
        assert!(error("{{run.id").unwrap().contains("unterminated"));
        assert!(error("run.id}}").unwrap().contains("unmatched"));
    }
}
