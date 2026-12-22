use super::*;
use alera_gpui_desktop::management_bots::{
    active_bot_sessions, should_clear_bot_creation, BotStore, BotWorktree,
};
use serde_json::json;

impl NativeManagementPanel {
    fn bots_context(&self) -> Option<(BotStore, ManagementRelay)> {
        let bridge = self.bots.bridge.as_ref()?;
        Some((
            BotStore::new(bridge.management_metadata_directory().to_owned()),
            bridge.management_relay(),
        ))
    }

    pub(super) fn current_bots_owner(&self) -> bool {
        self.bots
            .owner
            .as_ref()
            .is_some_and(|relay| self.same_bots_host(relay))
    }

    fn same_bots_host(&self, relay: &ManagementRelay) -> bool {
        self.bots
            .bridge
            .as_ref()
            .is_some_and(|bridge| bridge.owns_management_relay(relay))
    }

    pub(in crate::native_management_agent_ui) fn enter_bots_mode(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.pending_send.is_some() {
            return;
        }
        self.open = true;
        self.epoch = self.epoch.wrapping_add(1);
        self.mode = Mode::Bots;
        self.refresh_bots(cx);
        cx.notify();
    }

    pub(in crate::native_management_agent_ui) fn leave_bots_mode(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.mode = Mode::Sessions;
        self.list_due = true;
        self.history_due = true;
        self.refresh(cx);
        cx.notify();
    }

    pub(super) fn select_bot_row(&mut self, id: &str, open_home: bool, cx: &mut Context<Self>) {
        if self.bots.busy
            || !self.current_bots_owner()
            || self.bots.creation.is_some()
            || self.bots.editor.is_some()
            || self.bots.picker.is_some()
        {
            return;
        }
        let Some(bot) = self
            .bots
            .profiles
            .iter()
            .find(|bot| bot.id == id && (self.bots.show_archived || !bot.archived))
        else {
            return;
        };
        let archived_needs_verify = bot.archived && !bot.session_ids.is_empty() && !self.bots.ready;
        let home = if bot.archived || !self.bots.ready {
            None
        } else {
            bot.active_home(&self.bots.sessions)
                .map(|session| session.id.clone())
        };
        let ready = self.bots.ready;
        self.bots.selected_bot = Some(id.to_owned());
        self.bots.error = None;
        if archived_needs_verify {
            self.refresh_bots(cx);
            return;
        }
        if !ready {
            return;
        }
        if open_home {
            if let Some(home) = home {
                self.list_due = true;
                self.history_due = true;
                self.select_with_policy(Some(home), true, cx);
                return;
            }
        }
        cx.notify();
    }

    pub(super) fn refresh_bots(&mut self, cx: &mut Context<Self>) {
        if self.bots.busy {
            return;
        }
        if self.bots.owner.is_some() && !self.current_bots_owner() {
            self.bots = NativeBots {
                bridge: self.bots.bridge.clone(),
                ..Default::default()
            };
        }
        self.bots.ready = false;
        self.bots.sessions.clear();
        self.bots.error = None;
        let Some((store, relay)) = self.bots_context() else {
            self.bots.error = Some("A running Runtime Host is required.");
            cx.notify();
            return;
        };
        self.bots.busy = true;
        let query = relay.clone();
        cx.spawn(async move |owner, cx| {
            let (profiles, sessions, can_import) = cx
                .background_spawn(async move {
                    let profiles = store.load();
                    let sessions = query
                        .request("sessions", json!({"includeArchived":false}))
                        .and_then(|value| active_bot_sessions(&value));
                    (profiles, sessions, store.classic_available())
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.busy = false;
                if !view.same_bots_host(&relay) {
                    view.bots = NativeBots {
                        bridge: view.bots.bridge.clone(),
                        ..Default::default()
                    };
                    view.refresh_bots(cx);
                    return;
                }
                view.bots.owner = Some(relay);
                view.bots.can_import = can_import;
                match profiles {
                    Ok(profiles) => {
                        view.bots.profiles = profiles;
                        view.bots.ready = true;
                    }
                    Err(_) => {
                        view.bots.profiles.clear();
                        view.bots.error = Some("Cannot read local Bot profiles.");
                    }
                }
                match sessions {
                    Ok(sessions) => {
                        view.bots.sessions = sessions;
                        if view.bots.ready
                            && view.bots.creation.as_ref().is_some_and(|pending| {
                                should_clear_bot_creation(
                                    &pending.bot,
                                    &pending.session,
                                    &view.bots.profiles,
                                    &view.bots.sessions,
                                )
                            })
                        {
                            view.bots.creation = None;
                            view.bots.picker = None;
                            if view.bots.error
                                == Some("Session creation was not confirmed. Retry the same request.")
                            {
                                view.bots.error = None;
                            }
                        }
                    }
                    Err(_) if view.bots.error.is_none() => {
                        view.bots.error = Some("Host sessions could not be verified.")
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn edit_bot(&mut self, edit: BotEdit, cx: &mut Context<Self>) {
        if self.bots.busy
            || !self.bots.ready
            || !self.current_bots_owner()
            || self.bots.creation.is_some()
        {
            return;
        }
        let Some((store, relay)) = self.bots_context() else {
            return;
        };
        self.bots.busy = true;
        self.bots.error = None;
        let verifier = relay.clone();
        let new_bot = matches!(&edit, BotEdit::Upsert { id: None, .. });
        let archived_id = match &edit {
            BotEdit::Archive(id) => Some(id.clone()),
            _ => None,
        };
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    if let BotEdit::Link { session, .. }
                    | BotEdit::SetHome {
                        session: Some(session),
                        ..
                    } = &edit
                    {
                        let verified = active_bot_sessions(
                            &verifier.request("sessions", json!({"includeArchived":false}))?,
                        )?;
                        if !verified.iter().any(|row| &row.id == session) {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::NotFound,
                                "Session missing",
                            ));
                        }
                    }
                    store.apply(edit)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.busy = false;
                if !view.same_bots_host(&relay) {
                    view.refresh_bots(cx);
                    return;
                }
                match result {
                    Ok(profiles) => {
                        if new_bot {
                            view.bots.selected_bot =
                                profiles.last().map(|profile| profile.id.clone());
                        }
                        if let Some(archived_id) = archived_id {
                            if view
                                .bots
                                .creation
                                .as_ref()
                                .is_some_and(|pending| pending.bot == archived_id)
                            {
                                view.bots.creation = None;
                                if view.bots.error
                                    == Some(
                                        "Session creation was not confirmed. Retry the same request.",
                                    )
                                {
                                    view.bots.error = None;
                                }
                            }
                            if !view.bots.show_archived
                                && view.bots.selected_bot.as_deref() == Some(archived_id.as_str())
                            {
                                view.bots.selected_bot = profiles
                                    .iter()
                                    .find(|profile| !profile.archived)
                                    .map(|profile| profile.id.clone());
                            }
                        }
                        view.bots.profiles = profiles;
                        view.bots.picker = None;
                        view.bots.editor = None;
                    }
                    Err(_) => view.bots.error = Some("Bot changes could not be saved."),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn begin_bot_edit(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.bots.busy
            || !self.bots.ready
            || !self.current_bots_owner()
            || self.bots.creation.is_some()
        {
            return;
        }
        let prior = id
            .as_ref()
            .and_then(|id| self.bots.profiles.iter().find(|row| &row.id == id));
        let initial_name = prior.map(|bot| bot.name.as_str()).unwrap_or("");
        let initial_purpose = prior.map(|bot| bot.purpose.as_str()).unwrap_or("");
        let locale = self.locale;
        let name = cx.new(|cx| {
            let mut field = QuickOpenInput::with_placeholder(bot_text(locale, "Bot Name"), cx);
            field.set_query(initial_name, cx);
            field
        });
        let purpose = cx.new(|cx| {
            let mut field =
                QuickOpenInput::with_placeholder(bot_text(locale, "Purpose (Local Notes)"), cx);
            field.set_query(initial_purpose, cx);
            field
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&purpose, |_, _, cx| cx.notify()).detach();
        self.bots.picker = None;
        self.bots.editor = Some(BotEditor { id, name, purpose });
        self.bots.error = None;
        cx.notify();
    }

    pub(super) fn begin_bot_picker(&mut self, picker: BotPicker, cx: &mut Context<Self>) {
        if self.bots.busy
            || !self.bots.ready
            || !self.current_bots_owner()
            || self.bots.creation.is_some()
        {
            return;
        }
        let Some((_, relay)) = self.bots_context() else {
            return;
        };
        self.bots.editor = None;
        self.bots.error = None;
        self.bots.picker = Some(picker);
        if matches!(self.bots.picker, Some(BotPicker::Link(_))) {
            self.refresh_bots(cx);
            return;
        }
        let for_worktree = matches!(self.bots.picker, Some(BotPicker::Worktree(_, _)));
        let Some(bridge) = self.bots.bridge.clone() else {
            return;
        };
        self.bots.busy = true;
        self.bots.catalog = None;
        let query = relay.clone();
        cx.spawn(async move |owner, cx| {
            let (catalog, providers) = cx
                .background_spawn(async move {
                    if for_worktree {
                        (bridge.list_runtime_catalog().ok(), None)
                    } else {
                        let providers = query.request("providers", json!({})).ok();
                        let rows = providers
                            .as_ref()
                            .and_then(|value| value["items"].as_array());
                        let names = rows.map(|rows| {
                            rows.iter()
                                .filter(|row| row["available"] == true)
                                .filter_map(|row| row["provider"].as_str())
                                .filter(|id| !id.is_empty() && id.len() <= 64)
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        });
                        (None, names)
                    }
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.busy = false;
                if !view.same_bots_host(&relay) {
                    view.refresh_bots(cx);
                    return;
                }
                if for_worktree {
                    if catalog.is_none() {
                        view.bots.error = Some("Host worktrees could not be verified.");
                    }
                    view.bots.catalog = catalog;
                } else if let Some(BotPicker::Provider(_, options)) = view.bots.picker.as_mut() {
                    if let Some(providers) = providers {
                        *options = providers;
                    } else {
                        view.bots.error = Some("Host providers could not be verified.");
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn create_bot_session(
        &mut self,
        bot: String,
        provider: String,
        cx: &mut Context<Self>,
    ) {
        if self.bots.busy || !self.current_bots_owner() {
            return;
        }
        let Some((store, relay)) = self.bots_context() else {
            return;
        };
        if !self
            .bots
            .profiles
            .iter()
            .any(|profile| profile.id == bot && !profile.archived)
        {
            return;
        }
        if self.bots.creation.is_none()
            && !matches!(&self.bots.picker,
            Some(BotPicker::Provider(id, choices)) if id == &bot && choices.contains(&provider))
        {
            return;
        }
        let request = self
            .bots
            .creation
            .get_or_insert_with(|| BotCreation {
                bot,
                provider,
                session: uuid::Uuid::new_v4().to_string(),
            })
            .clone();
        let query = relay.clone();
        self.bots.busy = true;
        self.bots.error = None;
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let view = query.request(
                        "createSession",
                        json!({
                            "managementSessionId":request.session, "provider":request.provider,
                            "title":"New session", "mcpEnabled":false
                        }),
                    )?;
                    if view["record"]["id"].as_str() != Some(request.session.as_str()) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Session identity mismatch",
                        ));
                    }
                    let profiles = store.load()?;
                    if profiles.iter().any(|profile| {
                        profile.id == request.bot && profile.session_ids.contains(&request.session)
                    }) {
                        Ok(profiles)
                    } else {
                        store.apply(BotEdit::Link {
                            bot: request.bot,
                            session: request.session,
                        })
                    }
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.busy = false;
                if !view.same_bots_host(&relay) {
                    view.bots.creation = None;
                    view.refresh_bots(cx);
                    return;
                }
                match result {
                    Ok(profiles) => {
                        view.bots.profiles = profiles;
                        view.bots.creation = None;
                        view.bots.picker = None;
                        view.refresh_bots(cx);
                    }
                    Err(_) => {
                        view.bots.error =
                            Some("Session creation was not confirmed. Retry the same request.")
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn go_to_bot_worktree(&mut self, target: BotWorktree, cx: &mut Context<Self>) {
        if self.bots.busy || !self.current_bots_owner() {
            return;
        }
        let Some(bridge) = self.bots.bridge.clone() else {
            return;
        };
        let relay = bridge.management_relay();
        self.bots.busy = true;
        self.bots.error = None;
        cx.spawn(async move |owner, cx| {
            let resolved = cx
                .background_spawn(async move {
                    let catalog = bridge.list_runtime_catalog().ok()?;
                    exact_bot_workspace(&catalog, &target).map(|row| row.path.clone())
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.bots.busy = false;
                if !view.same_bots_host(&relay) {
                    view.refresh_bots(cx);
                    return;
                }
                if let Some(path) = resolved {
                    cx.emit(BotWorktreeNavigation(path));
                } else {
                    view.bots.error = Some("This worktree is no longer available.");
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
