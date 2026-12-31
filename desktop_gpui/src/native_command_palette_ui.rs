//! Native command palette. It only dispatches reviewed Workbench actions,
//! never a shortcut string, shell command, synthetic key event or arbitrary
//! action name. A modal ticket and live pane or preview identity fence every run.
use super::*;
use gpui_kit::component::list::ListItem;
use alera_gpui_desktop::command_palette::{
    palette_matches, PaletteMatch, PaletteOrigin, PaletteSelection, PaletteSplitOrigin,
};

pub(super) struct NativeCommandPalette {
    ticket: u64,
    input: Entity<QuickOpenInput>,
    origin: PaletteOrigin,
    selection: PaletteSelection,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Copy)]
enum PaletteRoute {
    Settings,
    QuickOpen,
    AddProject,
    CreateWorkspace,
    OpenExternalEditor,
    TerminalSearch,
    TerminalComposer,
    ToggleSidebar,
    ManagementAgent,
    ManagementAgentAnywhere,
    Navigate(bool),
    SearchFiles,
    ReplaceFiles,
    Save,
    References,
    Definition,
    Implementation,
    Reload,
    NewTerminal,
    CloseTab,
    AskEditorAi,
    SelectTab(TabShortcut),
    Split(PaneDirection),
    CloseSplit,
}

fn route(id: &str) -> Option<PaletteRoute> {
    Some(match id {
        "openSettings" => PaletteRoute::Settings,
        "openQuickOpen" => PaletteRoute::QuickOpen,
        "addProject" => PaletteRoute::AddProject,
        "createWorkspace" => PaletteRoute::CreateWorkspace,
        "openWorkspaceInZed" => PaletteRoute::OpenExternalEditor,
        "findInTerminal" => PaletteRoute::TerminalSearch,
        "toggleTerminalComposer" => PaletteRoute::TerminalComposer,
        "toggleSidebar" => PaletteRoute::ToggleSidebar,
        "toggleManagementAgent" => PaletteRoute::ManagementAgent,
        alera_gpui_desktop::shared_keyboard::TOGGLE_ANYWHERE => PaletteRoute::ManagementAgentAnywhere,
        "navigateBack" => PaletteRoute::Navigate(false),
        "navigateForward" => PaletteRoute::Navigate(true),
        "findInFiles" => PaletteRoute::SearchFiles,
        "replaceInFiles" => PaletteRoute::ReplaceFiles,
        "saveFile" => PaletteRoute::Save,
        "editorAssist" => PaletteRoute::AskEditorAi,
        "goToDefinition" => PaletteRoute::Definition,
        "goToImplementation" => PaletteRoute::Implementation,
        "findReferences" => PaletteRoute::References,
        "reloadDocument" => PaletteRoute::Reload,
        "newTerminalTab" => PaletteRoute::NewTerminal,
        "closeTab" => PaletteRoute::CloseTab,
        "nextTab" => PaletteRoute::SelectTab(TabShortcut::Next),
        "previousTab" => PaletteRoute::SelectTab(TabShortcut::Previous),
        "goToTab1" => PaletteRoute::SelectTab(TabShortcut::Number(1)),
        "goToTab2" => PaletteRoute::SelectTab(TabShortcut::Number(2)),
        "goToTab3" => PaletteRoute::SelectTab(TabShortcut::Number(3)),
        "goToTab4" => PaletteRoute::SelectTab(TabShortcut::Number(4)),
        "goToTab5" => PaletteRoute::SelectTab(TabShortcut::Number(5)),
        "goToTab6" => PaletteRoute::SelectTab(TabShortcut::Number(6)),
        "goToTab7" => PaletteRoute::SelectTab(TabShortcut::Number(7)),
        "goToTab8" => PaletteRoute::SelectTab(TabShortcut::Number(8)),
        "goToTab9" => PaletteRoute::SelectTab(TabShortcut::Number(9)),
        "splitRight" => PaletteRoute::Split(PaneDirection::Right),
        "splitDown" => PaletteRoute::Split(PaneDirection::Down),
        "closeSplit" => PaletteRoute::CloseSplit,
        _ => return None,
    })
}

impl Workbench {
    fn palette_origin(&self) -> PaletteOrigin {
        let pane = self.mixed_panes.focused_pane();
        PaletteOrigin {
            workspace_generation: self.workspace_generation,
            pane,
            active: self.mixed_panes.active_in(pane).cloned(),
            tabs: self.mixed_panes.tabs_in(pane).to_vec(),
            dashboard: self.global_agent_maximized,
            primary_preview_ticket: (pane == PaneSlot::Primary)
                .then(|| self.exposed_legacy_preview_ticket())
                .flatten(),
            obscured_primary: self.center_git_conflict_visible()
                || self.git_original_active
                || self.explorer_preview_active,
        }
    }

    fn palette_live_tab(&self, origin: &PaletteOrigin, cx: &App) -> bool {
        !origin.dashboard
            && (origin.pane != PaneSlot::Primary || !origin.obscured_primary)
            && origin.active.as_ref().is_some_and(|target| {
                self.mixed_tab_menu_target_is_current(
                    target,
                    origin.pane,
                    origin.workspace_generation,
                    cx,
                )
            })
    }

    fn palette_live_editor(&self, origin: &PaletteOrigin, cx: &App) -> bool {
        if !self.palette_live_tab(origin, cx) {
            return false;
        }
        let Some(WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        }) = origin.active.as_ref()
        else {
            return false;
        };
        *editor_epoch == self.editor_epoch
            && self.editor_for_pane(origin.pane).is_some_and(|editor| {
                editor.read(cx).active_tab_instance() == Some(*instance)
                    && editor.read(cx).can_receive_tab(cx)
            })
    }

    fn palette_route_available(
        &self,
        route: PaletteRoute,
        origin: &PaletteOrigin,
        cx: &App,
    ) -> bool {
        match route {
            PaletteRoute::ManagementAgentAnywhere => cfg!(windows),
            PaletteRoute::AddProject => self.can_add_project_shortcut(),
            PaletteRoute::CreateWorkspace => self.can_create_workspace_shortcut(),
            PaletteRoute::OpenExternalEditor => self.can_open_workspace_external_editor(),
            PaletteRoute::TerminalSearch => self.terminal_tool_available(
                origin.pane,
                native_terminal_tools_ui::TerminalToolKind::Search,
            ),
            PaletteRoute::TerminalComposer => self.terminal_tool_available(
                origin.pane,
                native_terminal_tools_ui::TerminalToolKind::Composer,
            ),
            PaletteRoute::Save | PaletteRoute::AskEditorAi => self.palette_live_editor(origin, cx),
            PaletteRoute::References | PaletteRoute::Definition | PaletteRoute::Implementation | PaletteRoute::Reload => {
                self.palette_live_editor(origin, cx)
                    && origin
                        .active
                        .as_ref()
                        .is_some_and(|target| self.mixed_editor_file(target, cx).is_some())
            }
            PaletteRoute::CloseTab => self.palette_live_tab(origin, cx),
            PaletteRoute::SelectTab(shortcut) => self
                .mixed_panes
                .shortcut_target(shortcut)
                .is_some_and(|target| self.mixed_tab_is_current(target, cx)),
            PaletteRoute::Split(_) => match origin.split_origin() {
                Some(PaletteSplitOrigin::Preview(ticket)) => {
                    self.can_split_legacy_preview(origin.workspace_generation, ticket, cx)
                }
                Some(PaletteSplitOrigin::Mixed(target)) => {
                    self.palette_live_tab(origin, cx)
                        && self.can_request_directional_split(target, cx)
                }
                None => false,
            },
            PaletteRoute::CloseSplit => !origin.dashboard && self.mixed_panes.has_secondary(),
            PaletteRoute::NewTerminal => {
                !self.agent_launch_busy
                    && !self.worktree_busy
                    && !self.mcp_workspace_create_busy
                    && self.terminals.tabs.len() < alera_gpui_desktop::terminal::MAX_OPEN_TABS
            }
            _ => true,
        }
    }

    fn palette_results(&self, query: &str) -> Vec<PaletteMatch> {
        palette_matches(
            query,
            &self.keyboard_settings,
            cfg!(target_os = "macos"),
            |source| tr(self.settings_menu_locale, source),
        )
    }

    fn palette_enabled_ids(
        &self,
        origin: &PaletteOrigin,
        results: &[PaletteMatch],
        cx: &App,
    ) -> Vec<&'static str> {
        if !origin.matches(&self.palette_origin()) {
            return Vec::new();
        }
        results
            .iter()
            .filter_map(|entry| {
                let id = entry.definition.id;
                route(id)
                    .filter(|route| self.palette_route_available(*route, origin, cx))
                    .map(|_| id)
            })
            .collect()
    }

    pub(super) fn open_command_palette_shortcut(
        &mut self,
        _: &OpenCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_command_palette(window, cx);
    }

    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.workbench_shortcut_ready(window, cx) {
            return;
        }
        // Do not steal an unfinished IME preedit from an editor or PTY.
        if self.terminal_input.read(cx).composing()
            || self.secondary_terminal_input.read(cx).composing()
            || self
                .all_editor_owners()
                .any(|editor| !editor.read(cx).can_receive_tab(cx))
        {
            return;
        }
        self.command_palette_ticket = self.command_palette_ticket.wrapping_add(1);
        let ticket = self.command_palette_ticket;
        let input = cx.new(|cx| {
            QuickOpenInput::with_placeholder(tr(self.settings_menu_locale, "Search commands"), cx)
        });
        let origin = self.palette_origin();
        let mut selection = PaletteSelection::default();
        let results = self.palette_results("");
        selection.reset("", &self.palette_enabled_ids(&origin, &results, cx));
        self.command_palette = Some(NativeCommandPalette {
            ticket,
            input: input.clone(),
            origin,
            selection,
            scroll: UniformListScrollHandle::new(),
        });
        self.explorer_context_menu = None;
        self.mixed_tab_context = None;
        cx.observe(&input, move |view: &mut Workbench, observed, cx| {
            let Some(palette) = view
                .command_palette
                .as_ref()
                .filter(|palette| palette.ticket == ticket)
            else {
                return;
            };
            let query = observed.read(cx).query().to_owned();
            if palette.selection.query() != query {
                let results = view.palette_results(&query);
                let enabled = view.palette_enabled_ids(&palette.origin, &results, cx);
                if let Some(palette) = view.command_palette.as_mut() {
                    palette.selection.reset(&query, &enabled);
                    palette.scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                }
            }
            cx.notify();
        })
        .detach();

        let owner = cx.entity().downgrade();
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let locale = owner
                .upgrade()
                .map(|entity| entity.read(cx).settings_menu_locale)
                .unwrap_or_default();
            if first_focus.replace(false) {
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
            let viewport = window.viewport_size();
            let width = (f32::from(viewport.width) - 32.0).max(1.0).min(730.0);
            let height = (f32::from(viewport.height) - 140.0).max(80.0).min(510.0);
            let cancel_owner = owner.clone();
            let content_owner = owner.clone();
            dialog
                .title(tr(locale, "Command Palette"))
                .w(px(width))
                .centered()
                .close_button(false)
                .overlay_closable(true)
                // The query input owns IME. Handle Escape and Enter ourselves,
                // after composition has completed, rather than default OK.
                .keyboard(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    cancel_owner
                        .update(cx, |view, cx| {
                            if view
                                .command_palette
                                .as_ref()
                                .is_some_and(|palette| palette.ticket == ticket)
                            {
                                view.command_palette = None;
                                cx.notify();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(true)
                })
                .content(move |container, _window, cx| {
                    let content = content_owner
                        .upgrade()
                        .and_then(|entity| {
                            entity.update(cx, |view, cx| {
                                view.render_command_palette(ticket, height, cx)
                            })
                        })
                        .unwrap_or_else(|| div().into_any_element());
                    container.child(content)
                })
        });
        cx.notify();
    }

    fn close_command_palette(&mut self, ticket: u64, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .command_palette
            .as_ref()
            .is_some_and(|palette| palette.ticket == ticket)
        {
            return;
        }
        self.command_palette = None;
        window.close_dialog(cx);
        cx.notify();
    }

    fn execute_palette_command(
        &mut self,
        ticket: u64,
        displayed_query: &str,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(palette) = self
            .command_palette
            .as_ref()
            .filter(|palette| palette.ticket == ticket)
        else {
            return;
        };
        if !window.has_active_dialog(cx) {
            return;
        }
        let input = palette.input.clone();
        if !input.update(cx, |input, cx| input.navigation_ready(window, cx)) {
            return;
        }
        let query = input.read(cx).query().to_owned();
        let origin = palette.origin.clone();
        if !origin.matches(&self.palette_origin()) {
            self.close_command_palette(ticket, window, cx);
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Command context changed; open the palette again",
            ));
            cx.notify();
            return;
        }
        let results = self.palette_results(&query);
        let enabled = self.palette_enabled_ids(&origin, &results, cx);
        if query != displayed_query || !palette.selection.can_execute(&query, id, &enabled) {
            return;
        }
        let Some(route) = route(id) else {
            return;
        };
        self.close_command_palette(ticket, window, cx);
        // Kit restores the previous focus synchronously. Close the palette
        // before dispatch, otherwise existing modal guards would reject it.
        // Recheck immediately in case focus restoration changed selection.
        if !self.workbench_shortcut_ready(window, cx)
            || !origin.matches(&self.palette_origin())
            || !self.palette_route_available(route, &origin, cx)
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Command context changed; open the palette again",
            ));
            cx.notify();
            return;
        }
        match route {
            PaletteRoute::Settings => {
                self.open_settings_shortcut(&OpenWorkbenchSettings, window, cx)
            }
            PaletteRoute::QuickOpen => self.toggle_file_search(window, cx),
            PaletteRoute::AddProject => self.add_project_shortcut(&AddWorkbenchProject, window, cx),
            PaletteRoute::CreateWorkspace => {
                self.create_workspace_shortcut(&CreateWorkbenchWorkspace, window, cx)
            }
            PaletteRoute::OpenExternalEditor => self.open_workspace_external_editor_shortcut(
                &OpenWorkspaceExternalEditor,
                window,
                cx,
            ),
            PaletteRoute::TerminalSearch => {
                self.find_terminal_shortcut(&FindInTerminal, window, cx)
            }
            PaletteRoute::TerminalComposer => {
                self.composer_terminal_shortcut(&ToggleTerminalComposer, window, cx)
            }
            PaletteRoute::ToggleSidebar => {
                self.toggle_projects_sidebar_shortcut(&ToggleProjectsSidebar, window, cx)
            }
            PaletteRoute::ManagementAgent => {
                self.toggle_management_shortcut(&ToggleManagementAgent, window, cx)
            }
            PaletteRoute::ManagementAgentAnywhere => self.toggle_management_anywhere(cx),
            PaletteRoute::Navigate(forward) => {
                self.navigate_workspace_shortcut(forward, window, cx)
            }
            PaletteRoute::SearchFiles => self.open_content_search_panel(window, cx),
            PaletteRoute::ReplaceFiles => {
                self.replace_in_files_shortcut(&ReplaceInFiles, window, cx)
            }
            PaletteRoute::Save => self.save_editor(cx),
            PaletteRoute::AskEditorAi => self.open_focused_editor_assist(window, cx),
            PaletteRoute::References => self.run_language_navigation(alera_gpui_desktop::native_language_server::NavigationKind::References, window, cx),
            PaletteRoute::Definition => self.run_language_navigation(alera_gpui_desktop::native_language_server::NavigationKind::Definition, window, cx),
            PaletteRoute::Implementation => self.run_language_navigation(alera_gpui_desktop::native_language_server::NavigationKind::Implementation, window, cx),
            PaletteRoute::Reload => {
                self.reload_document_shortcut(&ReloadWorkbenchDocument, window, cx)
            }
            PaletteRoute::NewTerminal => {
                self.new_terminal_shortcut(&NewWorkbenchTerminal, window, cx)
            }
            PaletteRoute::CloseTab => {
                if let Some(target) = origin.active.as_ref() {
                    self.request_close_mixed_tab(target, window, cx);
                }
            }
            PaletteRoute::SelectTab(shortcut) => {
                self.select_mixed_tab_shortcut(shortcut, window, cx)
            }
            PaletteRoute::Split(direction) => match origin.split_origin() {
                Some(PaletteSplitOrigin::Preview(ticket)) => self.request_legacy_preview_split(
                    origin.workspace_generation,
                    ticket,
                    direction,
                    window,
                    cx,
                ),
                Some(PaletteSplitOrigin::Mixed(target)) => {
                    self.request_directional_split(target, direction, window, cx)
                }
                None => {}
            },
            PaletteRoute::CloseSplit => self.close_split_shortcut(&CloseWorkbenchSplit, window, cx),
        }
    }

    /// The Kit Input's own Up/Down actions can consume the keys before
    /// bubbling. Route only focused palette navigation before keymap dispatch.
    pub(super) fn handle_palette_navigation(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(palette) = self.command_palette.as_ref() else { return false; };
        if !window.has_active_dialog(cx) {
            return false;
        }
        let input = palette.input.clone();
        if !input.update(cx, |input, cx| input.navigation_ready(window, cx)) {
            return false;
        }
        let ticket = palette.ticket;
        if key == "escape" {
            self.close_command_palette(ticket, window, cx);
            return true;
        }
        if !matches!(key, "up" | "down" | "enter") {
            return false;
        }
        let query = input.read(cx).query().to_owned();
        let results = self.palette_results(&query);
        let enabled = self.palette_enabled_ids(&palette.origin, &results, cx);
        let selection_changed = palette.selection.query() != query;
        let palette = self.command_palette.as_mut().expect("active palette checked above");
        if selection_changed {
            // Do not execute an Enter against a just-replaced result set.
            palette.selection.reset(&query, &enabled);
            palette.scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        } else if key == "enter" {
            if let Some(id) = palette.selection.selected() {
                self.execute_palette_command(ticket, &query, id, window, cx);
            }
        } else {
            let selected = palette.selection.move_by(if key == "up" { -1 } else { 1 }, &enabled);
            if let Some(index) =
                selected.and_then(|id| results.iter().position(|entry| entry.definition.id == id))
            {
                palette.scroll.scroll_to_item(index, gpui::ScrollStrategy::Nearest);
            }
        }
        cx.notify();
        true
    }

    fn render_command_palette(
        &self,
        ticket: u64,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let palette = self
            .command_palette
            .as_ref()
            .filter(|palette| palette.ticket == ticket)?;
        let locale = self.settings_menu_locale;
        let query = palette.input.read(cx).query().to_owned();
        let results = self.palette_results(&query);
        let enabled = self.palette_enabled_ids(&palette.origin, &results, cx);
        let selected = palette.selection.selected();
        let origin_changed = !palette.origin.matches(&self.palette_origin());
        let mut body = div()
            .id("native-command-palette")
            .key_context("AleraGpuiCommandPalette")
            .w_full()
            .h(px(height))
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(palette.input.clone());
        if origin_changed {
            body = body.child(div().text_xs().text_color(rgb(AGENT_BLOCKED)).child(tr(
                locale,
                "Command context changed; open the palette again",
            )));
        }
        if results.is_empty() {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "No commands match")),
            );
        } else {
            body = body.child(
                gpui::uniform_list(
                    "native-command-palette-results", results.len(),
                    cx.processor({
                        let selection_current = palette.selection.query() == query;
                        move |_, range: std::ops::Range<usize>, _, cx| {
                            range.map(|index| {
                                let entry = &results[index];
                        let id = entry.definition.id;
                        let available = enabled.contains(&id);
                        let is_selected =
                            available && selected == Some(id) && selection_current;
                        let description = if id == "closeTab" {
                            tr(locale, "Close the active tab.")
                        } else if id == "findReferences" {
                            tr(
                                locale,
                                "Find semantic references when enabled; otherwise search whole identifiers in saved files",
                            )
                        } else {
                            entry.description.clone()
                        };
                        let binding = if entry.binding.is_empty() {
                            tr(locale, "No shortcut")
                        } else {
                            entry.binding.clone()
                        };
                        let displayed_query = query.clone();
                        ListItem::new(format!("native-command-{id}"))
                            .w_full().min_w_0().h(px(56.0)).px_3().py_1().rounded_sm()
                            .selected(is_selected)
                            .disabled(!available)
                            .accessibility_label(format!("{} · {}", entry.label, binding))
                            .child(
                                div().w_full().min_w_0().flex().items_center().gap_3()
                                    .child(icon(UiIcon::Keyboard, 16.0, MUTED))
                                    .child(
                                        div().flex_1().min_w_0().flex().flex_col().gap_1()
                                            .child(div().text_sm().truncate().child(entry.label.clone()))
                                            .child(div().text_xs().truncate().text_color(rgb(MUTED)).child(description)),
                                    )
                                    .child(
                                        div().text_xs().text_color(rgb(MUTED)).max_w(px(160.0)).truncate()
                                            .child(if available { binding } else {
                                                tr(locale, "Unavailable in current context")
                                            }),
                                    ),
                            )
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if available {
                                    view.execute_palette_command(
                                        ticket,
                                        &displayed_query,
                                        id,
                                        window,
                                        cx,
                                    );
                                }
                            }))
                            }).collect::<Vec<_>>()
                        }
                    }),
                ).track_scroll(&palette.scroll).flex_1().min_h_0().w_full(),
            );
        }
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .border_t_1()
                .border_color(rgb(BORDER))
                .pt_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(
                            locale,
                            "Use Up and Down to navigate, Enter to run, or Escape to close.",
                        )),
                )
                .child(
                    native_components::action_button(
                        "close-command-palette",
                        tr(locale, "Cancel"),
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.close_command_palette(ticket, window, cx)
                    })),
                ),
        );
        Some(body.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::shared_keyboard::CLASSIC_SHORTCUTS;

    #[test]
    fn every_supported_classic_command_has_a_reviewed_palette_route() {
        for definition in CLASSIC_SHORTCUTS {
            assert_eq!(
                route(definition.id).is_some(),
                definition.connected && definition.id != "openCommandPalette",
                "{}",
                definition.id
            );
        }
        assert!(route("unknownCommand").is_none());
        assert!(route("terminal.exec").is_none());
    }
}
