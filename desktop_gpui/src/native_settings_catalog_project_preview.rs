//! Explicit Host Project Settings detail and edit presentation.
use super::*;

impl Workbench {
    /// Worktree rules are shown only after the user explicitly chooses Edit.
    /// The generic Settings search/summary never shows copied paths or setup
    /// shell commands, which may contain project-local secrets.
    fn render_host_project_worktree_editor(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let copies = self.project_settings_copy_inputs.len();
        let setups = self.project_settings_setup_inputs.len();
        div()
            .id("host-project-worktree-editor")
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Worktree Copy Rules ({copies})")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Relative paths only. From is required; empty To uses From. Overwrite controls replacing an existing destination."),
            )
            .children(self.project_settings_copy_inputs.iter().enumerate().map(|(index, rule)| {
                div()
                    .id(("project-copy-rule-editor", index))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT))
                            .child(format!("Copy rule {}", index + 1)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(110.0))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_xs().text_color(rgb(MUTED)).child("From"))
                                    .child(
                                        div()
                                            .p_2()
                                            .border_1()
                                            .rounded_md()
                                            .border_color(rgb(BORDER))
                                            .bg(rgb(TOOLBAR))
                                            .child(rule.from.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(110.0))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_xs().text_color(rgb(MUTED)).child("To (optional)"))
                                    .child(
                                        div()
                                            .p_2()
                                            .border_1()
                                            .rounded_md()
                                            .border_color(rgb(BORDER))
                                            .bg(rgb(TOOLBAR))
                                            .child(rule.to.clone()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                native_components::action_button(
                                    format!("project-copy-overwrite-{index}"),
                                    if rule.overwrite { "Overwrite: ON" } else { "Overwrite: OFF" },
                                    rule.overwrite,
                                    false,
                                ).on_click(cx.listener(move |view, _, _, cx| {
                                    view.toggle_host_project_copy_overwrite(index, cx);
                                })),
                            )
                            .child(
                                native_components::action_button(
                                    format!("project-copy-remove-{index}"),
                                    "Remove rule",
                                    false,
                                    true,
                                ).on_click(cx.listener(move |view, _, _, cx| {
                                    view.remove_host_project_copy_rule(index, cx);
                                })),
                            ),
                    )
            }))
            .child(
                native_components::action_button(
                    "project-copy-rule-add", "+ Add Copy Rule", false, false,
                ).on_click(cx.listener(|view, _, _, cx| {
                    view.add_host_project_copy_rule(cx);
                })),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("Worktree Setup Commands ({setups})")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Commands run only during later worktree setup; editing these does not execute anything now. Empty commands are omitted when saving."),
            )
            .children(self.project_settings_setup_inputs.iter().enumerate().map(|(index, command)| {
                div()
                    .id(("project-setup-command-editor", index))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(TEXT))
                            .child(format!("Setup command {}", index + 1)),
                    )
                    .child(
                        div()
                            .min_h(px(55.0))
                            .p_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(BORDER))
                            .bg(rgb(TOOLBAR))
                            .child(command.clone()),
                    )
                    .child(
                        native_components::action_button(
                            format!("project-setup-remove-{index}"),
                            "Remove command",
                            false,
                            true,
                        ).on_click(cx.listener(move |view, _, _, cx| {
                            view.remove_host_project_setup_command(index, cx);
                        })),
                    )
            }))
            .child(
                native_components::action_button(
                    "project-setup-command-add", "+ Add Setup Command", false, false,
                ).on_click(cx.listener(|view, _, _, cx| {
                    view.add_host_project_setup_command(cx);
                })),
            )
            .into_any_element()
    }

    /// Only the effective, registered Host ProjectConfig is summarized here.
    /// Worktree setup commands and prompt bodies are counted, not displayed,
    /// because a search preview must not reveal potential secret values.
    pub(super) fn render_host_project_settings(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let project_id = self.runtime_catalog.as_ref().and_then(|catalog| {
            alera_gpui_desktop::project_settings_preview::selected_project_for_settings(
                catalog,
                self.model.root(),
                self.project_settings_selected_project_id.as_deref(),
            )
        });
        let project = self.runtime_catalog.as_ref().and_then(|catalog| {
            catalog
                .projects
                .iter()
                .find(|project| Some(project.id.as_str()) == project_id)
        });
        let project_name = project
            .map(|project| project.name.clone())
            .unwrap_or_else(|| "No registered Host projects".to_owned());
        let project_choices = self
            .runtime_catalog
            .as_ref()
            .map(|catalog| {
                catalog
                    .projects
                    .iter()
                    .map(|p| (p.id.clone(), p.name.clone(), p.root.display().to_string()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let loaded = project_id.is_some()
            && self.project_settings_project_id.as_deref() == project_id
            && !self.project_settings_loading
            && self.project_settings_error.is_none();
        let rows = if loaded {
            self.project_settings_rows.clone()
        } else {
            Vec::new()
        };
        let editing = self.project_settings_editing;
        let busy = self.project_settings_save_busy;
        let config_source = self.project_settings_source;
        let repo_config_error = self.project_settings_repo_error;
        let confirm_repo_fallback = self.project_settings_use_repo_confirmed;
        let save_status = self.project_settings_save_status.clone();
        let draft_provider = self.project_settings_draft_provider.clone();
        let status = if self.project_settings_loading {
            "Loading Host ProjectConfig…".to_owned()
        } else if let Some(error) = self.project_settings_error.as_deref() {
            error.to_owned()
        } else if loaded {
            "Runtime Host effective configuration · paths, setup commands and prompt text remain hidden until you choose Edit."
                .to_owned()
        } else {
            "Refresh to inspect this registered project's actual configuration.".to_owned()
        };
        div()
            .p_3()
            .bg(rgb(PANEL))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(TEXT))
                                    .child("Project Settings"),
                            )
                            .child(div().text_xs().text_color(rgb(MUTED)).child(project_name)),
                    )
                    .child(
                        native_components::action_button(
                            "native-settings-host-project-config-refresh",
                            if self.project_settings_loading { "Loading…" } else if editing || busy {
                                "Finish editing first"
                            } else if project.is_none() {
                                "Refresh Projects"
                            } else {
                                "Refresh Config"
                            },
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            if view.project_settings_loading || view.project_settings_save_busy || view.project_settings_editing {
                                view.project_settings_save_status = "Save or Cancel the current draft before refreshing".into();
                                cx.notify();
                                return;
                            }
                            if view.runtime_catalog.as_ref().and_then(|catalog| {
                                alera_gpui_desktop::project_settings_preview::selected_project_for_settings(
                                    catalog,
                                    view.model.root(),
                                    view.project_settings_selected_project_id.as_deref(),
                                )
                            }).is_none() {
                                view.refresh_project_tree(cx);
                            } else {
                                view.refresh_host_project_settings(cx);
                            }
                        })),
                    ),
            )
            .child(div().text_xs().text_color(rgb(MUTED)).child(status))
            .when(!project_choices.is_empty(), |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child("Registered Projects"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child("Choose a project's settings without switching your active Workspace. Save or Cancel an open draft first."),
                        )
                        .child(
                            div()
                                .id("host-project-settings-project-list")
                                .max_h(px(190.0))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(
                                    project_choices.into_iter().enumerate().map(|(index, (id, name, root))| {
                                        let selected = Some(id.as_str()) == project_id;
                                        gpui_kit::component::list::ListItem::new(("host-project-settings-choice", index))
                                            .w_full().min_w_0().p_2()
                                            .selected(selected)
                                            .disabled(busy || editing)
                                            .accessibility_label(format!("{name} · {root}"))
                                            .child(div().w_full().min_w_0().flex().flex_col().gap_1()
                                                .child(div().text_sm().truncate().child(name))
                                                .child(div().text_xs().text_color(rgb(MUTED)).truncate().child(root)))
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.select_host_project_settings_project(&id, cx);
                                            }))
                                    })
                                ),
                        ),
                )
            })
            .when(loaded, |panel| {
                panel.child(
                    div().flex().items_center().justify_between().gap_2()
                        .p_2().rounded_md().border_1().border_color(rgb(BORDER))
                        .child(div().text_xs().text_color(rgb(TEXT)).child("Effective config source"))
                        .child(div().text_xs().text_color(rgb(MUTED))
                            .child(config_source.map(HostProjectConfigOrigin::label).unwrap_or("Unknown"))),
                )
            })
            .when(loaded && repo_config_error, |panel| {
                panel.child(div().text_xs().text_color(rgb(MUTED))
                    .child("Repository alera.toml is invalid; Host reported defaults. Fix that file before relying on repository setup."))
            })
            .children(rows.into_iter().enumerate().map(|(i, (name, value))| {
                div()
                    .id(("native-host-project-config-row", i))
                    .flex()
                    .justify_between()
                    .gap_3()
                    .p_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(div().text_xs().text_color(rgb(TEXT)).child(name))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(value))
            }))
            .when(loaded
                && config_source == Some(HostProjectConfigOrigin::UiOverride)
                && !editing && !busy, |panel| {
                panel.child(
                    div().flex().flex_col().gap_2()
                        .child(div().text_xs().text_color(rgb(MUTED))
                            .child("Use Repo File removes only the Host UI override. A valid alera.toml takes effect; without one, defaults apply."))
                        .child(
                            div().flex().flex_wrap().gap_2()
                                .child(
                                    native_components::action_button(
                                        "host-project-config-use-repo",
                                        if confirm_repo_fallback {
                                            "Confirm Remove UI Override"
                                        } else {
                                            "Use Repo File"
                                        },
                                        false,
                                        confirm_repo_fallback,
                                    ).on_click(cx.listener(|view, _, _, cx| {
                                        view.use_repo_file_for_project_settings(cx);
                                    })),
                                )
                                .when(confirm_repo_fallback, |row| {
                                    row.child(
                                        native_components::action_button(
                                            "host-project-config-use-repo-cancel",
                                            "Keep UI Override",
                                            false, false,
                                        ).on_click(cx.listener(|view, _, _, cx| {
                                            view.cancel_use_repo_file_confirmation(cx);
                                        })),
                                    )
                                }),
                        ),
                )
            })
            .when(loaded && !editing && !busy, |panel| {
                panel.child(
                    native_components::action_button(
                        "host-project-config-edit",
                        "Edit Project Settings",
                        false,
                        false,
                    ).on_click(cx.listener(|view, _, _, cx| {
                        view.begin_host_project_settings_edit(cx);
                    })),
                )
            })
            .when(loaded && editing && !busy, |panel| {
                let choices: [(&'static str, Option<&'static str>); 4] = [
                    ("Auto-detect", None),
                    ("GitHub", Some("github")),
                    ("GitLab", Some("gitlab")),
                    ("Azure DevOps", Some("azureDevops")),
                ];
                panel.child(
                    div()
                        .id("host-project-config-edit-form")
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT))
                                .child("Git Hosting Provider"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .children(choices.into_iter().enumerate().map(|(index, (label, choice))| {
                                    let selected = draft_provider.as_deref() == choice;
                                    native_components::choice_button(
                                        ("host-project-config-provider", index), label, selected, !busy && editing,
                                    )
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if !view.project_settings_save_busy && view.project_settings_editing {
                                                view.project_settings_draft_provider = choice.map(str::to_owned);
                                                cx.notify();
                                            }
                                        }))
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(format!(
                                    "Selected: {}",
                                    draft_provider.as_deref().unwrap_or("Auto-detect"),
                                )),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(TEXT))
                                .child("New Workspace · Prompt Append"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child("Project instructions are revealed only in Edit mode. Worktree Copy Rules and Setup Commands can be edited below; Save updates the Host config only after a version check."),
                        )
                        .child(
                            div()
                                .id("host-project-config-prompt-input")
                                .rounded_md()
                                .min_h(px(110.0))
                                .p_2()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .bg(rgb(TOOLBAR))
                                .child(self.project_settings_prompt_input.clone()),
                        )
                        .child(self.render_host_project_worktree_editor(cx))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    native_components::action_button(
                                        "host-project-config-save",
                                        if busy { "Saving…" } else { "Save to Host" },
                                        busy,
                                        false,
                                    )
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.save_host_project_settings_edit(cx);
                                    })),
                                )
                                .child(
                                    native_components::action_button(
                                        "host-project-config-cancel",
                                        "Cancel",
                                        busy,
                                        false,
                                    )
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.cancel_host_project_settings_edit(cx);
                                    })),
                                ),
                        ),
                )
            })
            .when(busy, |panel| {
                panel.child(div().p_2().text_xs().text_color(rgb(MUTED))
                    .child("Saving to Host; editing is locked until readback completes…"))
            })
            .children(project_id.map(|id|self.render_automation_policy_settings("project",id,cx)))
            .when(!save_status.is_empty(), |panel| {
                panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(save_status),
                )
            })
            .into_any_element()
    }
}
