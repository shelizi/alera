//! Sleep for one Worktree or a whole Project. Like Classic, one click opens a
//! confirmation, and a refusal shows the reason the Host gave.
use super::*;
use alera_gpui_desktop::terminal::TerminalSession;
use alera_gpui_desktop::worktree_progress::{WorktreeOperation, WorktreeProgress, WorktreeStep};

const SHOWN_AGENTS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SleepScope {
    Workspace,
    Project,
}

/// What Sleep ends, read from the Host when the user asks for it.
struct SleepImpact {
    agents: Vec<String>,
    tabs: usize,
}

fn sleeping_agents(
    sessions: &[TerminalSession],
    workspaces: &[(String, String)],
    titles: &HashMap<String, String>,
) -> Vec<String> {
    sessions
        .iter()
        .filter_map(|session| {
            let (_, workspace) = workspaces.iter().find(|(id, _)| *id == session.workspace_id)?;
            let agent = native_agent_quota_ui::classic_agent_display_name(session.display_agent()?);
            let mut label = agent.to_owned();
            if let Some(title) = titles.get(&session.tab_id).filter(|title| *title != agent) {
                label = format!("{label} · {title}");
            }
            Some(if workspaces.len() > 1 { format!("{workspace}: {label}") } else { label })
        })
        .collect()
}

fn read_sleep_impact(
    bridge: &RuntimeCliBridge,
    workspaces: &[(String, String)],
) -> std::io::Result<SleepImpact> {
    let mut titles = HashMap::new();
    let mut tabs = 0;
    for (id, _) in workspaces {
        for tab in bridge.host_tab_pin_list(id)? {
            tabs += 1;
            if let Some(title) = tab.title {
                titles.insert(tab.id, title);
            }
        }
    }
    let agents = sleeping_agents(&bridge.list_terminals()?, workspaces, &titles);
    Ok(SleepImpact { agents, tabs })
}

impl Workbench {
    pub(super) fn open_sidebar_workspace_sleep(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let found = self.runtime_catalog.iter().flat_map(|catalog| &catalog.workspaces)
            .find(|workspace| workspace.id == id && !workspace.is_archived)
            .map(|workspace| (workspace.id.clone(), workspace.name.clone()));
        if let Some(workspace) = found {
            let name = workspace.1.clone();
            self.review_sidebar_sleep(SleepScope::Workspace, name, vec![workspace], window, cx);
        }
    }

    pub(super) fn open_sidebar_project_sleep(
        &mut self,
        project_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(catalog) = self.runtime_catalog.clone() else { return };
        let name = catalog.projects.iter().find(|project| project.id == project_id)
            .map(|project| project.name.clone()).unwrap_or_default();
        let workspaces: Vec<_> = catalog.workspaces.iter()
            .filter(|workspace| workspace.project_id == project_id && !workspace.is_archived)
            .map(|workspace| (workspace.id.clone(), workspace.name.clone()))
            .collect();
        if !workspaces.is_empty() {
            self.review_sidebar_sleep(SleepScope::Project, name, workspaces, window, cx);
        }
    }

    fn review_sidebar_sleep(
        &mut self,
        scope: SleepScope,
        name: String,
        workspaces: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        if self.sleep_paths(&workspaces).iter().any(|(_, path)| self.worktree_operation_running(path)) {
            self.model.set_info_status(tr(locale, "Another Worktree operation is already running"));
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.report_sleep_failure(scope, &tr(locale, "Alera CLI unavailable"), cx);
            return;
        };
        cx.spawn_in(window, async move |view, cx| {
            let (impact, workspaces) = cx.background_spawn(async move {
                (read_sleep_impact(&bridge, &workspaces), workspaces)
            }).await;
            let _ = view.update_in(cx, |view, window, cx| match impact {
                // A second click while the first one was still reading.
                Ok(_) if window.has_active_dialog(cx) => {}
                Ok(impact) => view.confirm_sidebar_sleep(scope, name, workspaces, impact, window, cx),
                Err(error) => view.report_sleep_failure(scope, &error.to_string(), cx),
            });
        }).detach();
    }

    fn confirm_sidebar_sleep(
        &mut self,
        scope: SleepScope,
        name: String,
        workspaces: Vec<(String, String)>,
        impact: SleepImpact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let message = match scope {
            SleepScope::Workspace => tr(locale, "This closes all tabs and terminal sessions for \"{name}\". The workspace, branch, and files will be preserved."),
            SleepScope::Project => tr(locale, "This closes all tabs and terminal sessions in all {workspaces} workspaces of \"{name}\". Worktrees, branches, and files will be preserved.")
                .replace("{workspaces}", &workspaces.len().to_string()),
        }.replace("{name}", &name);
        let tabs = tr(locale, "Tabs to close: {count}").replace("{count}", &impact.tabs.to_string());
        let agents = if impact.agents.is_empty() {
            tr(locale, "No Agent is running here.")
        } else {
            tr(locale, "Agents to end: {count}").replace("{count}", &impact.agents.len().to_string())
        };
        let mut listed: Vec<String> = impact.agents.iter().take(SHOWN_AGENTS).cloned().collect();
        if impact.agents.len() > SHOWN_AGENTS {
            listed.push(tr(locale, "{count} more")
                .replace("{count}", &(impact.agents.len() - SHOWN_AGENTS).to_string()));
        }
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, workspaces) = (owner.clone(), workspaces.clone());
            dialog
                .title(tr(locale, match scope {
                    SleepScope::Workspace => "Sleep Workspace?",
                    SleepScope::Project => "Sleep Project?",
                }))
                .width(px(460.0))
                .description(div().min_w_0().flex().flex_col().gap_2().text_sm()
                    .child(message.clone())
                    .child(div().text_color(rgb(TEXT)).child(tabs.clone()))
                    .child(div().text_color(rgb(TEXT)).child(agents.clone()))
                    .children(listed.iter().map(|agent| div().pl_3().truncate().child(agent.clone())))
                    .child(tr(locale, "Files open in the editor stay open.")))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, match scope {
                        SleepScope::Workspace => "Sleep",
                        SleepScope::Project => "Sleep All",
                    }),
                    true,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| view.run_sidebar_sleep(scope, workspaces.clone(), cx));
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    /// The rows of these workspaces, by the path the Host registered.
    fn sleep_paths(&self, workspaces: &[(String, String)]) -> Vec<(String, PathBuf)> {
        self.runtime_catalog.iter().flat_map(|catalog| &catalog.workspaces)
            .filter(|known| workspaces.iter().any(|(id, _)| *id == known.id))
            .map(|known| (known.id.clone(), known.path.clone()))
            .collect()
    }

    fn run_sidebar_sleep(
        &mut self,
        scope: SleepScope,
        workspaces: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let paths: HashMap<String, PathBuf> = self.sleep_paths(&workspaces).into_iter().collect();
        let free = !paths.values().any(|path| self.worktree_operation_running(path));
        let Some(bridge) = self.runtime_bridge.clone().filter(|_| free) else {
            self.model.set_info_status(tr(locale, "Another Worktree operation is already running"));
            cx.notify();
            return;
        };
        let total = workspaces.len();
        for (index, (id, _)) in workspaces.iter().enumerate() {
            if let Some(path) = paths.get(id) {
                let mut progress = WorktreeProgress::new(WorktreeOperation::Sleep, WorktreeStep::Waiting);
                progress.place = (total > 1).then_some((index + 1, total));
                self.worktree_progress.insert(path.clone(), progress);
            }
        }
        cx.notify();
        cx.spawn(async move |view, cx| {
            let mut failures = Vec::new();
            for (id, name) in &workspaces {
                let path = paths.get(id).cloned().unwrap_or_default();
                let _ = view.update(cx, |view, cx| {
                    view.set_worktree_step(&path, WorktreeStep::ClosingSessions);
                    cx.notify();
                });
                let (bridge, id) = (bridge.clone(), id.clone());
                let result = cx.background_spawn(async move { bridge.sleep_registered_workspace(&id) }).await;
                let _ = view.update(cx, |view, cx| {
                    match result {
                        Ok(()) => view.set_worktree_step(&path, WorktreeStep::UpdatingList),
                        Err(error) => {
                            let reason = tr_message(locale, &error.to_string());
                            view.fail_worktree_operation(&path, reason.clone());
                            failures.push(if total > 1 { format!("{name}: {reason}") } else { reason });
                        }
                    }
                    cx.notify();
                });
            }
            let _ = view.update(cx, |view, cx| {
                // A session list that was requested before the sleep still
                // names the ended terminals, so it must be read again.
                view.agent_presence_event_generation = view.agent_presence_event_generation.wrapping_add(1);
                view.refresh_terminals(cx);
                view.refresh_project_tree(cx);
                view.refresh_worktrees(cx);
            });
            for _ in 0..100 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if !matches!(view.update(cx, |view, _| view.terminal_list_loading || view.project_tree_loading), Ok(true)) {
                    break;
                }
            }
            let _ = view.update(cx, |view, cx| {
                for path in paths.values() {
                    if view.worktree_operation_running(path) {
                        view.worktree_progress.remove(path);
                    }
                }
                if failures.is_empty() {
                    view.model.set_success_status(tr(locale, match scope {
                        SleepScope::Workspace => "Workspace slept",
                        SleepScope::Project => "Project slept",
                    }));
                } else {
                    let mut reason = failures.join("; ");
                    if total > 1 {
                        reason = format!("{reason} ({})", tr(locale, "{done} of {total} slept")
                            .replace("{done}", &(total - failures.len()).to_string())
                            .replace("{total}", &total.to_string()));
                    }
                    view.report_sleep_failure(scope, &reason, cx);
                }
                cx.notify();
            });
        }).detach();
    }

    fn report_sleep_failure(&mut self, scope: SleepScope, reason: &str, cx: &mut Context<Self>) {
        let failed = tr(self.settings_menu_locale, match scope {
            SleepScope::Workspace => "Could not sleep workspace",
            SleepScope::Project => "Could not sleep project",
        });
        self.model.set_error_status(format!("{failed}: {reason}"));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(workspace: &str, tab: &str, agent: Option<&str>, running: bool) -> TerminalSession {
        TerminalSession {
            handle: tab.into(),
            workspace_id: workspace.into(),
            tab_id: tab.into(),
            running,
            agent_type: None,
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: agent.map(Into::into),
        }
    }

    #[test]
    fn sleep_names_only_the_running_agents_of_the_chosen_workspaces() {
        let sessions = [
            session("a", "1", Some("claude"), true),
            session("a", "2", None, true),
            session("a", "3", Some("codex"), false),
            session("b", "4", Some("codex"), true),
            session("c", "5", Some("claude"), true),
        ];
        let titles = HashMap::from([("1".to_owned(), "Fix login".to_owned()), ("4".to_owned(), "Codex".to_owned())]);
        let one = [("a".to_owned(), "alpha".to_owned())];
        assert_eq!(sleeping_agents(&sessions, &one, &titles), ["Claude · Fix login"]);
        let two = [one[0].clone(), ("b".to_owned(), "beta".to_owned())];
        assert_eq!(sleeping_agents(&sessions, &two, &titles), ["alpha: Claude · Fix login", "beta: Codex"]);
    }
}
