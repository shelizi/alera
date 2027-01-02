//! Questions before something is deleted. Enter never answers them: the delete
//! button has to be chosen.
use super::*;
use alera_gpui_desktop::runtime_catalog::RuntimeCatalog;
use native_components::action_button;
use native_project_sidebar_ui::SidebarWorkspaceAction;
use std::rc::Rc;

const SHOWN_WORKSPACES: usize = 8;

/// Cancel and the delete button of a question. Its dialog answers `on_ok` with
/// `false`, so the key that confirms other dialogs does nothing here.
pub(super) fn delete_footer(
    locale: UiLocale,
    confirm: String,
    on_confirm: Rc<dyn Fn(&mut Window, &mut gpui::App)>,
) -> gpui::Div {
    question_footer(locale, confirm, true, on_confirm)
}

/// The same two buttons for a question that removes nothing.
pub(super) fn question_footer(
    locale: UiLocale,
    confirm: impl Into<gpui::SharedString>,
    destructive: bool,
    on_confirm: Rc<dyn Fn(&mut Window, &mut gpui::App)>,
) -> gpui::Div {
    guarded_footer(tr(locale, "Cancel"), confirm, destructive, on_confirm, None)
}

/// A dialog runs `on_ok` both for its own button and for Enter, so a question
/// that Enter must not answer brings its buttons along and answers `on_ok` with
/// `false`. Closing through `Cancel` here runs no dialog callback.
pub(super) fn guarded_footer(
    cancel: impl Into<gpui::SharedString>,
    confirm: impl Into<gpui::SharedString>,
    destructive: bool,
    on_confirm: Rc<dyn Fn(&mut Window, &mut gpui::App)>,
    on_cancel: Option<Rc<dyn Fn(&mut Window, &mut gpui::App)>>,
) -> gpui::Div {
    // The smoke runs press these buttons where they were painted.
    crate::native_git_compare_viewport::compare_toolbar_row("question", &["cancel", "confirm"])
        .flex()
        .justify_end()
        .gap_2()
        .child(
            action_button("delete-question-cancel", cancel, false, false)
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    if let Some(on_cancel) = &on_cancel {
                        on_cancel(window, cx);
                    }
                }),
        )
        .child(
            action_button("delete-question-confirm", confirm, !destructive, destructive).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    on_confirm(window, cx);
                },
            ),
        )
}

struct CatalogDeletion {
    title: &'static str,
    message: String,
    confirm: &'static str,
    workspaces: Vec<String>,
}

/// The words of Classic, and which workspaces are touched.
fn catalog_deletion(
    locale: UiLocale,
    catalog: &RuntimeCatalog,
    action: &SidebarWorkspaceAction,
) -> Option<CatalogDeletion> {
    let workspaces = catalog.workspaces.iter();
    let (title, message, name, confirm, workspaces): (_, _, _, _, Vec<_>) = match action {
        SidebarWorkspaceAction::DeleteSection { id } => (
            "Delete Section?",
            "Delete \"{name}\"? Its workspaces will be preserved and moved to Others.",
            &catalog
                .sections
                .iter()
                .find(|section| section.id == *id)?
                .name,
            "Delete Section",
            workspaces
                .filter(|workspace| workspace.section_id.as_ref() == Some(id))
                .collect(),
        ),
        SidebarWorkspaceAction::DeleteTag { id } => (
            "Delete Tag",
            "Delete the tag \"#{name}\"? It will be removed from every workspace that uses it.",
            &catalog.tags.iter().find(|tag| tag.id == *id)?.name,
            "Delete",
            workspaces
                .filter(|workspace| workspace.tag_ids.contains(id))
                .collect(),
        ),
        _ => return None,
    };
    Some(CatalogDeletion {
        title,
        message: tr(locale, message).replace("{name}", name),
        confirm,
        workspaces: workspaces
            .iter()
            .map(|workspace| workspace.name.clone())
            .collect(),
    })
}

fn affected_lines(locale: UiLocale, workspaces: &[String]) -> Vec<String> {
    if workspaces.is_empty() {
        return vec![tr(locale, "No workspace uses it.")];
    }
    let mut lines = vec![tr(locale, "Affected workspaces: {count}")
        .replace("{count}", &workspaces.len().to_string())];
    lines.extend(workspaces.iter().take(SHOWN_WORKSPACES).cloned());
    if workspaces.len() > SHOWN_WORKSPACES {
        lines.push(tr(locale, "{count} more").replace(
            "{count}",
            &(workspaces.len() - SHOWN_WORKSPACES).to_string(),
        ));
    }
    lines
}

impl Workbench {
    pub(super) fn ask_catalog_deletion(
        &mut self,
        key: String,
        action: SidebarWorkspaceAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let Some(question) = self
            .runtime_catalog
            .as_ref()
            .and_then(|catalog| catalog_deletion(locale, catalog, &action))
        else {
            self.model
                .set_status("Classic workspace catalog unavailable; operation refused");
            cx.notify();
            return;
        };
        let lines = affected_lines(locale, &question.workspaces);
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, key, action) = (owner.clone(), key.clone(), action.clone());
            let on_confirm: Rc<dyn Fn(&mut Window, &mut gpui::App)> =
                Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        view.sidebar_pending_action = Some(key.clone());
                        view.begin_sidebar_workspace_action(action.clone(), window, cx);
                        view.sidebar_pending_action = None;
                    });
                });
            dialog
                .title(tr(locale, question.title))
                .width(px(460.))
                .description(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_sm()
                        .child(question.message.clone())
                        .children(lines.iter().cloned().map(|line| div().child(line))),
                )
                .footer(delete_footer(
                    locale,
                    tr(locale, question.confirm),
                    on_confirm,
                ))
                .on_ok(|_, _, _| false)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::runtime_catalog::{RuntimeSection, RuntimeTag, RuntimeWorkspace};

    fn workspace(name: &str, section: Option<&str>, tags: &[&str]) -> RuntimeWorkspace {
        RuntimeWorkspace {
            id: name.into(),
            project_id: "p".into(),
            name: name.into(),
            path: PathBuf::new(),
            branch: None,
            is_pinned: false,
            tag_names: Vec::new(),
            tag_ids: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            section_id: section.map(str::to_owned),
            parent_workspace_id: None,
            is_archived: false,
        }
    }

    #[test]
    fn the_question_names_what_is_deleted_and_the_workspaces_it_touches() {
        let catalog = RuntimeCatalog {
            workspaces: vec![
                workspace("one", Some("s"), &["t"]),
                workspace("two", None, &["t"]),
            ],
            sections: vec![RuntimeSection {
                id: "s".into(),
                name: "Later".into(),
            }],
            tags: vec![RuntimeTag {
                id: "t".into(),
                name: "ui".into(),
            }],
            ..Default::default()
        };
        let ask = |action| catalog_deletion(UiLocale::English, &catalog, &action).unwrap();
        let section = ask(SidebarWorkspaceAction::DeleteSection { id: "s".into() });
        assert!(section.message.contains("\"Later\""));
        assert_eq!(section.workspaces, ["one"]);
        let tag = ask(SidebarWorkspaceAction::DeleteTag { id: "t".into() });
        assert!(tag.message.contains("\"#ui\""));
        assert_eq!(tag.workspaces, ["one", "two"]);
    }

    /// The buttons of `confirm()` share their handler with Enter.
    #[test]
    fn no_question_is_confirmed_by_enter() {
        fn visit(directory: &std::path::Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(directory).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    visit(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs")
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains(concat!(".confirm", "()"))
                {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        visit(&source, &mut found);
        assert!(found.is_empty(), "use guarded_footer in {found:?}");
    }

    #[test]
    fn a_long_list_is_cut_and_an_empty_one_says_so() {
        let many: Vec<String> = (0..11).map(|index| index.to_string()).collect();
        let lines = affected_lines(UiLocale::English, &many);
        assert_eq!(lines.len(), SHOWN_WORKSPACES + 2);
        assert_eq!(lines.last().unwrap(), "3 more");
        assert_eq!(
            affected_lines(UiLocale::English, &[]),
            ["No workspace uses it."]
        );
    }
}
