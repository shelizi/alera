//! Projects page: the registered projects on the left, one editor on the right.
use super::*;
use crate::native_settings_resource_layout::{
    confirm_settings_action, detail_group, empty_state, master_detail, master_header, master_item,
    stacked_field,
};
use crate::native_settings_row::{setting_dropdown, setting_note, setting_row, CONTROL_WIDTH};
use crate::native_settings_ui::native_settings_scrolling::{scrolls_before_page, with_scrollbar};
use gpui::SharedString;
use gpui_kit::{base::ScrollbarAxis, component::checkbox::Checkbox};

/// Name order, ignoring case first, like Classic's project lists.
fn project_order(left: &str, right: &str) -> std::cmp::Ordering {
    left.to_lowercase()
        .cmp(&right.to_lowercase())
        .then_with(|| left.cmp(right))
}

fn source_label(origin: Option<HostProjectConfigOrigin>, repo_error: bool) -> &'static str {
    match origin {
        _ if repo_error => "Repo File Error",
        Some(HostProjectConfigOrigin::UiOverride) => "UI Override",
        Some(HostProjectConfigOrigin::RepoFile) => "Repo File",
        _ => "None",
    }
}

impl Workbench {
    fn settings_project_id(&self) -> Option<&str> {
        let catalog = self.runtime_catalog.as_ref()?;
        alera_gpui_desktop::project_settings_preview::selected_project_for_settings(
            catalog,
            self.model.root(),
            self.project_settings_selected_project_id.as_deref(),
        )
    }

    fn choose_settings_project(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_project_id() == Some(id.as_str())
            && self.project_settings_project_id.as_deref() == Some(id.as_str())
        {
            return;
        }
        if !self.project_settings_changed(cx) {
            self.select_host_project_settings_project(&id, cx);
            return;
        }
        let locale = self.settings_menu_locale;
        confirm_settings_action(
            tr(locale, "Discard Unsaved Changes?"),
            tr(
                locale,
                "The changes to this project's settings have not been saved.",
            ),
            tr(locale, "Discard"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                view.discard_project_settings_draft(cx);
                view.select_host_project_settings_project(&id, cx);
            },
            window,
            cx,
        );
    }

    fn confirm_use_repo_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let project = self.project_settings_project_id.clone();
        confirm_settings_action(
            tr(locale, "Use Repo File"),
            tr(locale, "This removes the UI override, including unsaved changes here. The repository's alera.toml takes effect, or the defaults if there is none. No repository file is changed."),
            tr(locale, "Use Repo File"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                if view.project_settings_project_id == project {
                    view.use_repo_file_for_project_settings(cx);
                }
            },
            window,
            cx,
        );
    }

    pub(super) fn render_host_project_settings(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut projects = self
            .runtime_catalog
            .as_ref()
            .map(|catalog| {
                catalog
                    .projects
                    .iter()
                    .map(|project| {
                        (
                            project.id.clone(),
                            project.name.clone(),
                            project.root.display().to_string(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        projects.sort_by(|left, right| project_order(&left.1, &right.1));
        let selected = self.settings_project_id();
        let current = projects
            .iter()
            .find(|(id, ..)| Some(id.as_str()) == selected)
            .cloned();
        let refresh = native_components::compact_action(
            "native-settings-host-project-config-refresh",
            tr(locale, "Refresh"),
            !self.project_settings_loading && !self.project_settings_save_busy,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            if view.settings_project_id().is_none() {
                view.refresh_project_tree(cx);
            } else {
                view.refresh_host_project_settings(cx);
            }
        }));
        let Some((id, name, root)) = current else {
            return div()
                .px_4()
                .pb_4()
                .child(empty_state(
                    tr(locale, "No projects"),
                    tr(locale, "Add a project before configuring workspace setup."),
                ))
                .child(div().flex().child(refresh))
                .into_any_element();
        };
        let rows = projects
            .into_iter()
            .enumerate()
            .map(|(index, (project, name, root))| {
                master_item(
                    ("host-project-settings-choice", index),
                    name,
                    root,
                    project == id,
                    !self.project_settings_save_busy,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.choose_settings_project(project.clone(), window, cx)
                }))
            });
        let master = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(master_header(tr(locale, "Projects"), refresh))
            .child(scrolls_before_page(
                with_scrollbar(
                    div()
                        .id("host-project-settings-project-list")
                        .track_scroll(&self.settings_projects_scroll)
                        .max_h(px(420.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .pr(px(16.0))
                        .children(rows),
                    "host-project-settings-project-scrollbar",
                    &self.settings_projects_scroll,
                    ScrollbarAxis::Vertical,
                ),
                &self.settings_projects_scroll,
            ));
        let loaded = self.project_settings_project_id.as_deref() == Some(id.as_str())
            && !self.project_settings_loading
            && self.project_settings_error.is_none();
        let detail = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(if loaded && self.project_settings_editing {
                self.render_project_editor(name, root, cx)
            } else {
                let status = if self.project_settings_loading {
                    tr(locale, "Loading...")
                } else if let Some(error) = &self.project_settings_error {
                    tr(locale, error)
                } else {
                    tr_message(locale, &self.project_settings_save_status)
                };
                setting_note(status).into_any_element()
            })
            .child(self.render_automation_policy_settings("project", &id, cx));
        master_detail(master, detail)
    }

    fn render_project_editor(
        &self,
        name: String,
        root: String,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ready = !self.project_settings_save_busy;
        let repo_error = self.project_settings_repo_error;
        let source = source_label(self.project_settings_source, repo_error);
        let mut source_rows = vec![setting_row(
            tr(locale, "Config Source"),
            root,
            150.0,
            native_components::status_tag(tr(locale, source), BORDER, TEXT),
        )
        .into_any_element()];
        if repo_error {
            source_rows.push(
                div()
                    .p_4()
                    .text_xs()
                    .text_color(rgb(AGENT_WAITING))
                    .child(tr(locale, "The repository's alera.toml is invalid, so the defaults apply. Fix that file, or save an override here."))
                    .into_any_element(),
            );
        }
        let providers = [
            ("", tr(locale, "Auto-Detect")),
            ("github", "GitHub".to_owned()),
            ("gitlab", "GitLab".to_owned()),
            ("azureDevops", "Azure DevOps".to_owned()),
        ]
        .map(|(value, label)| (value.to_owned(), SharedString::from(label)));
        let provider = setting_dropdown(
            "host-project-config-provider",
            self.project_settings_draft_provider
                .as_deref()
                .unwrap_or_default(),
            providers,
            ready,
            cx.listener(|view, provider: &str, _, cx| {
                view.project_settings_draft_provider =
                    (!provider.is_empty()).then(|| provider.to_owned());
                cx.notify();
            }),
        );
        let status = &self.project_settings_save_status;
        let is_override = self.project_settings_source == Some(HostProjectConfigOrigin::UiOverride);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(detail_group(
                name,
                tr(locale, "UI overrides take precedence over repo files."),
                source_rows,
            ))
            .child(detail_group(
                tr(locale, "New Workspace"),
                tr(locale, "Project instructions appended to prompts that start an agent."),
                vec![stacked_field(
                    tr(locale, "Prompt Append"),
                    SharedString::default(),
                    self.project_settings_prompt_input.clone(),
                )
                .into_any_element()],
            ))
            .child(detail_group(
                tr(locale, "Dispatch Instructions"),
                tr(locale, "Project instructions appended to every dispatched worker task."),
                vec![stacked_field(
                    tr(locale, "Dispatch Instructions"),
                    SharedString::default(),
                    self.project_settings_dispatch_input.clone(),
                )
                .into_any_element()],
            ))
            .child(detail_group(
                tr(locale, "Pull Requests"),
                tr(locale, "Git hosting provider used for pull requests and checks."),
                vec![setting_row(
                    tr(locale, "Hosting Provider"),
                    tr(locale, "Auto-detect uses public hosts. Select GitHub for GitHub Enterprise Server."),
                    CONTROL_WIDTH,
                    provider,
                )
                .into_any_element()],
            ))
            .child(self.render_project_copy_rules(ready, cx))
            .child(self.render_project_setup_commands(ready, cx))
            .when(!status.is_empty(), |editor| {
                editor.child(setting_note(tr(locale, status)))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .when(is_override, |actions| {
                        actions.child(
                            native_components::action_button(
                                "host-project-config-use-repo",
                                tr(locale, "Use Repo File"),
                                false,
                                false,
                            )
                            .disabled(!ready)
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.confirm_use_repo_file(window, cx)
                            })),
                        )
                    })
                    .child(
                        native_components::action_button(
                            "host-project-config-save",
                            tr(locale, if ready { "Save Override" } else { "Saving" }),
                            true,
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.save_host_project_settings_edit(cx)
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_project_copy_rules(&self, ready: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let labelled = |label: &str, input: &Entity<QuickOpenInput>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(setting_note(tr(locale, label)))
                .child(input.clone())
        };
        let mut rows = self
            .project_settings_copy_inputs
            .iter()
            .enumerate()
            .map(|(index, rule)| {
                div()
                    .p_4()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(labelled("From", &rule.from))
                    .child(labelled("To", &rule.to))
                    .child(
                        Checkbox::new(("project-copy-overwrite", index))
                            .checked(rule.overwrite)
                            .disabled(!ready)
                            .tooltip(tr(locale, "Overwrite existing destination"))
                            .on_change(cx.listener(move |view, _: &bool, _, cx| {
                                view.toggle_host_project_copy_overwrite(index, cx)
                            })),
                    )
                    .child(
                        icon_button(
                            ("project-copy-remove", index),
                            UiIcon::Delete,
                            tr(locale, "Remove Copy Rule"),
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.remove_host_project_copy_rule(index, cx)
                        })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            rows.push(
                div()
                    .p_4()
                    .child(setting_note(tr(locale, "No copy rules")))
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .p_4()
                .flex()
                .child(
                    native_components::action_button(
                        "project-copy-rule-add",
                        tr(locale, "Add Copy Rule"),
                        false,
                        false,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, _, cx| view.add_host_project_copy_rule(cx))),
                )
                .into_any_element(),
        );
        detail_group(
            tr(locale, "Copy Rules"),
            tr(locale, "Files copied from the main worktree. Gitignored matches from .worktreeinclude are copied too."),
            rows,
        )
    }

    fn render_project_setup_commands(
        &self,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut rows = self
            .project_settings_setup_inputs
            .iter()
            .enumerate()
            .map(|(index, command)| {
                div()
                    .p_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(command.clone()))
                    .child(
                        icon_button(
                            ("project-setup-remove", index),
                            UiIcon::Delete,
                            tr(locale, "Remove Setup Command"),
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.remove_host_project_setup_command(index, cx)
                        })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            rows.push(
                div()
                    .p_4()
                    .child(setting_note(tr(locale, "No setup commands")))
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .p_4()
                .flex()
                .child(
                    native_components::action_button(
                        "project-setup-command-add",
                        tr(locale, "Add Setup Command"),
                        false,
                        false,
                    )
                    .disabled(!ready)
                    .on_click(
                        cx.listener(|view, _, _, cx| view.add_host_project_setup_command(cx)),
                    ),
                )
                .into_any_element(),
        );
        detail_group(
            tr(locale, "Setup Commands"),
            tr(locale, "Commands run from the new linked workspace."),
            rows,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_are_ordered_by_name_ignoring_case() {
        let mut names = ["beta", "Alpha", "alpha", "Gamma"];
        names.sort_by(|left, right| project_order(left, right));
        assert_eq!(names, ["Alpha", "alpha", "beta", "Gamma"]);
    }

    #[test]
    fn an_invalid_repo_file_is_named_as_the_source() {
        let repo = Some(HostProjectConfigOrigin::RepoFile);
        assert_eq!(source_label(repo, true), "Repo File Error");
        assert_eq!(source_label(repo, false), "Repo File");
        assert_eq!(source_label(None, false), "None");
    }
}
