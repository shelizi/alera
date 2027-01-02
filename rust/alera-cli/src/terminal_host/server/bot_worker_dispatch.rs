//! Starts the workers a management Agent hands tasks to. A worker of a Bot is
//! recorded before it starts, so its Bot can be told about it later. Other
//! management chats start workers without a record.
use super::dispatch_profiles::dispatch_profile;
use super::management_action_requests::{action_error, failed, uncertain};
use super::work_titles::TitleOrigin;
use super::ServerActor;
use crate::management_actions::{
    DispatchRequest, ManagementAction, Outcome, WorkerChoice, WorkerTarget,
};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::agent_descriptor::{agent_descriptor, AgentHookStrategy};
use alera_core::runtime::{
    BotAssignmentEvent, BotReportFormat, NewBotAssignment, BOT_ASSIGNMENT_LIMIT, BOT_WORKTREE_BUSY,
    BOT_WORK_PAUSED, EXTERNAL_BUSY, EXTERNAL_NEEDS_FRESH_WORKTREE, EXTERNAL_NOT_SHARED,
    EXTERNAL_PROFILE_PREFIX, EXTERNAL_UNAVAILABLE,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashSet;

/// A worker reads the words of the user as they are. "Let an Agent do this"
/// made one start another Agent instead of doing the work.
const FOR_YOU_ROLE: &str = "\n\n[Alera] This task is yours. When the user asks here or later for an Agent or a worker to do something, you are that Agent: do the work yourself in this folder, do not start another Agent because of those words, and report when the work itself is finished. Combine independent small lookups in one call, read enough context at once, and save long output to a file before reading only the relevant parts.";
const FOR_YOU: &str = "\n\n[Alera] This task is yours. When the user asks here or later for an Agent or a worker to do something, you are that Agent: do the work yourself in this folder, do not start another Agent because of those words, and report when the work itself is finished. Combine independent small lookups in one call, read enough context at once, and save long output to a file before reading only the relevant parts. End your final reply with a summary block starting on its own line with ALERA_SUMMARY (outside any code block), at most 1500 characters, covering: what you did and the commit hash if any; test results (state explicitly if tests were not run); anything unfinished, failing, or uncertain (must be included); and anything the user needs to decide.";

/// Short localized outline-report request used when `bots.reportFormat` is `outline`.
pub(super) fn outline_instruction(language: &str) -> &'static str {
    match language {
        "traditionalChinese" => "回報只列大綱：提交編號、重點檔案、測試紀錄路徑與通過／失敗數、未確認或風險；失敗、改設計或有風險才寫細節；無提交或測試（如調查）寫結論與依據位置。",
        "simplifiedChinese" => "回报只列大纲：提交编号、重点文件、测试日志路径与通过／失败数、未确认或风险；失败、改设计或有风险才写细节；无提交或测试（如调查）写结论与依据位置。",
        "japanese" => "報告は概要のみ：コミットID、主要ファイル、テスト記録のパスと成功／失敗数、未確認事項・リスク。失敗・設計変更・リスク時のみ詳細を記載。コミットやテストがない作業は結論と根拠の場所を記載。",
        _ => "Report outline only: commit hash, key files, test log path and pass/fail counts, unverified items or risks. Add details only for failures, design changes, or risks. Without commits or tests (e.g. investigation), give the conclusion and evidence location.",
    }
}

/// The words of the user stay as they are; only the trailing Alera notice changes.
pub(super) fn worker_prompt_with(task: &str, format: BotReportFormat, language: &str) -> String {
    match format {
        BotReportFormat::Full => format!("{task}{FOR_YOU}"),
        BotReportFormat::Outline => {
            format!("{task}{FOR_YOU_ROLE}\n{}", outline_instruction(language))
        }
    }
}

/// Default full-format wrapper retained for legacy prompt-matching tests.
#[cfg(test)]
pub(super) fn worker_prompt(task: &str) -> String {
    worker_prompt_with(task, BotReportFormat::Full, "english")
}

/// What a Bot or the user is told when a worker may not start.
pub(super) fn refusal(error: &anyhow::Error) -> String {
    match error.to_string().as_str() {
        BOT_ASSIGNMENT_LIMIT => {
            "This Bot has as many workers as the user allows at the same time. Wait until one of them reports. Only the user can raise the limit, with Workers at the Same Time in the settings of the lead.".into()
        }
        BOT_WORK_PAUSED => "This Bot is paused. Only the user can resume it.".into(),
        BOT_WORKTREE_BUSY => {
            "Another worker is active in this workspace. Choose another one or wait.".into()
        }
        EXTERNAL_UNAVAILABLE => {
            "This external Agent cannot be given work. List the profiles again.".into()
        }
        EXTERNAL_NOT_SHARED => {
            "The user has not shared this project with external Agents. Only the user can do that.".into()
        }
        EXTERNAL_NEEDS_FRESH_WORKTREE => {
            "An external Agent works only in a new worktree that ran no setup. Create one with alera.create_workspace and skipSetup true, then propose the worker there.".into()
        }
        EXTERNAL_BUSY => {
            "This external Agent has as much work as the user allows at the same time. Wait until one of it reports, or give this to another Agent.".into()
        }
        _ => "The assignment could not be recorded, so no worker was started.".into(),
    }
}

impl ServerActor {
    async fn cache_dispatched_model(&self, outcome: &Outcome, model: Option<&str>) {
        let (Outcome::Applied(receipt), Some(model)) = (outcome, model) else {
            return;
        };
        let Some(tab_id) = receipt["tabId"].as_str() else {
            return;
        };
        if let Err(error) = self.remember_agent_model(tab_id, model).await {
            tracing::warn!("the dispatched model was not cached: {error}");
        }
    }

    pub(super) async fn bot_of_chat(&self, chat: Option<&str>) -> HostResult<Option<String>> {
        let Some(chat) = chat else { return Ok(None) };
        Ok(self
            .bots()
            .await?
            .bots
            .into_iter()
            .find(|bot| bot.session_ids.iter().any(|id| id == chat))
            .map(|bot| bot.id))
    }

    #[cfg(windows)]
    fn observe_active_dispatch_disk(&self, workspace: &str) {
        let store = self.runtime_store.clone();
        let workspace = workspace.to_owned();
        let tick = self.bot_wakes.tick.clone();
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let Ok(thresholds) = store.disk_space_thresholds_gb().await else {
                return;
            };
            if thresholds.is_empty() {
                return;
            }
            let Ok(Some((drive, available, threshold))) =
                tokio::task::spawn_blocking(move || sample_active_disk(&workspace, &thresholds))
                    .await
            else {
                return;
            };
            let Ok(state) = store.room_state().await else {
                return;
            };
            let Some(bot) = state.lead_bot_id else { return };
            let Ok(chats) = store.room_chats().await else {
                return;
            };
            let Some(chat) = chats
                .into_iter()
                .find(|chat| chat.project_id.is_none() && chat.bot_id == bot)
            else {
                return;
            };
            match store
                .observe_dispatch_disk_space(
                    &drive,
                    available,
                    threshold,
                    &bot,
                    &chat.chat_id,
                    Utc::now(),
                )
                .await
            {
                Ok(true) => tick.ask(&inbox),
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "could not record a disk space reminder"),
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn propose_worker(
        &mut self,
        generation: &str,
        workspace_id: &str,
        profile_id: Option<String>,
        choice: WorkerChoice,
        title: Option<String>,
        text: String,
        despite_low_memory: bool,
        dispatch: DispatchRequest,
    ) -> HostResult<Value> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        if let Some(agent) = profile_id
            .as_deref()
            .and_then(|id| id.strip_prefix(EXTERNAL_PROFILE_PREFIX))
        {
            self.enforce_dispatch(chat.as_deref(), "external", &mut choice.clone(), &dispatch)
                .await?;
            return self
                .propose_external_worker(generation, workspace_id, agent, choice, title, text)
                .await;
        }
        let workspace = self.management_workspace_target(workspace_id).await?;
        let (profile, choice, model_note, dispatch_selection) = match profile_id {
            Some(id) => {
                let profile = dispatch_profile(&self.runtime_store, &id)
                    .await?
                    .ok_or_else(|| HostError::state("Configured Agent profile not found."))?;
                let mut choice = choice;
                let exception = self
                    .enforce_dispatch(chat.as_deref(), &profile.agent_type, &mut choice, &dispatch)
                    .await?;
                let model_note = self.check_worker_choice(&profile, &choice)?;
                (
                    profile,
                    choice,
                    model_note,
                    exception.map(|id| json!({"userNamedAgentMessageId":id})),
                )
            }
            None => {
                let (profile, effective_choice, model_note, selection) = self
                    .select_dispatch_target(workspace_id, &choice, &dispatch)
                    .await?;
                (profile, effective_choice, model_note, Some(selection))
            }
        };
        if let Some(bot) = self.bot_of_chat(chat.as_deref()).await? {
            self.runtime_store
                .check_bot_dispatch(&bot, workspace_id)
                .await
                .map_err(|error| HostError::state(refusal(&error)))?;
            if !despite_low_memory {
                self.refuse_low_memory()?;
            }
        }
        let project_id = workspace.project_id.clone();
        let target = WorkerTarget {
            workspace,
            provider: profile.agent_type,
            profile_id: profile.id,
            profile_revision: profile.revision,
            profile_name: profile.name,
            dispatch: Some(dispatch),
            choice,
        };
        let instructions = self.dispatch_instructions(&project_id).await;
        let inferred_type = alera_core::runtime::infer_usage_work_type(
            target
                .dispatch
                .as_ref()
                .and_then(|d| d.work_type.as_deref()),
            title.as_deref(),
        );
        let quota_view = self.cached_quota_view().await.ok();
        let canonical = alera_core::agent_descriptor::canonical_agent_id(&target.provider)
            .unwrap_or(target.provider.as_str());
        let work_estimate = match super::bot_quota_pacing::resolve_profile_quota_row(
            quota_view.as_ref(),
            canonical,
        ) {
            super::bot_quota_pacing::ResolvedProfileAccount::Bound { account_key, .. } => {
                self.agent_quota_pace.estimate_work(
                    &target.provider,
                    account_key,
                    target.choice.model.as_deref(),
                    target.choice.effort.as_deref(),
                    inferred_type.as_deref(),
                )
            }
            super::bot_quota_pacing::ResolvedProfileAccount::Ambiguous
            | super::bot_quota_pacing::ResolvedProfileAccount::Missing => {
                crate::agent_quota::WorkEstimate::NoData
            }
        };
        let mut proposal = self
            .management_agent
            .propose_action(
                generation,
                ManagementAction::StartWorker {
                    target,
                    title,
                    text,
                },
            )
            .map_err(action_error)?;
        if let Some(instructions) = &instructions {
            if let Some(action_id) = proposal["actionId"].as_str() {
                self.management_agent.set_action_dispatch_instructions(
                    generation,
                    action_id,
                    Some(instructions.clone()),
                );
            }
            if let Some(action) = proposal.get_mut("action").and_then(Value::as_object_mut) {
                action.insert("dispatchInstructions".to_owned(), json!(instructions));
            }
        }
        self.show_agents_beside(&mut proposal, workspace_id, None);
        if let Some(note) = model_note {
            proposal["modelNote"] = json!(note);
        }
        if let Some(selection) = dispatch_selection {
            proposal["dispatchSelection"] = selection;
        }
        proposal["workEstimate"] = work_estimate.to_json();
        Ok(proposal)
    }

    pub(super) async fn dispatch_instructions(&self, project_id: &str) -> Option<String> {
        match crate::project_management::effective_project_config(&self.runtime_store, project_id)
            .await
        {
            Ok(config) => config
                .config
                .dispatch_instructions
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty()),
            Err(error) => {
                tracing::warn!(%error, "could not load project dispatch instructions");
                None
            }
        }
    }

    pub(super) async fn start_management_worker(
        &mut self,
        client_id: u64,
        chat: Option<&str>,
        id: &str,
        target: &WorkerTarget,
        title: Option<String>,
        text: String,
    ) -> Outcome {
        let workspace = &target.workspace;
        if !self.management_workspace_still_matches(workspace).await
            || !self
                .mutation_queue
                .permits_workspace_execution(&self.runtime_store, &workspace.workspace_id, None)
                .await
        {
            return failed("Workspace changed or is currently being mutated.");
        }
        let mut exception = None;
        if let Some(dispatch) = &target.dispatch {
            let mut choice = target.choice.clone();
            match self
                .enforce_dispatch(chat, &target.provider, &mut choice, dispatch)
                .await
            {
                Ok(id) if choice == target.choice => exception = id,
                Ok(_) => return failed("The dispatch order changed. Request a new proposal."),
                Err(error) => return failed(&error.to_string()),
            }
        }
        let mut text = text;
        let instructions = self.dispatch_instructions(&workspace.project_id).await;
        if let Some(instructions) = &instructions {
            text.push_str("\n\nProject dispatch instructions:\n");
            text.push_str(instructions);
        }
        if target.profile_id.starts_with(EXTERNAL_PROFILE_PREFIX) {
            return self
                .store_external_worker(chat, id, target, title, text)
                .await;
        }
        let profile = dispatch_profile(&self.runtime_store, &target.profile_id)
            .await
            .ok()
            .flatten();
        if !profile.is_some_and(|profile| profile.revision == target.profile_revision) {
            return failed("Agent profile changed since review; request a new proposal.");
        }
        let bot = match self.bot_of_chat(chat).await {
            Ok(bot) => bot,
            Err(_) => return failed("The Bots are unavailable, so no worker was started."),
        };
        let report_format = self
            .runtime_store
            .bot_report_format()
            .await
            .unwrap_or_default();
        let report_language = self.current_report_language().await;
        // The action ID makes the launch idempotent.
        let mut request = json!({"workspaceId":workspace.workspace_id,"profileId":target.profile_id,
            "prompt":worker_prompt_with(&text, report_format, &report_language),"clientMutationId":id});
        target.choice.add_to(&mut request);
        let (Some(bot), Some(chat)) = (bot, chat) else {
            return match self.launch_agent_profile(Some(client_id), &request).await {
                Ok(result) => {
                    let outcome = self.started_worker(&workspace.workspace_id, &result);
                    self.cache_dispatched_model(&outcome, target.choice.model.as_deref())
                        .await;
                    if let Some(title) = &title {
                        self.name_started(&outcome, title, TitleOrigin::Given).await;
                    }
                    outcome
                }
                Err(_) => uncertain("Agent launch did not return a verified receipt; inspect the workspace before retrying."),
            };
        };
        let origin = TitleOrigin::of(title.as_deref());
        let new = NewBotAssignment {
            id: id.to_owned(),
            bot_id: bot.clone(),
            chat_id: chat.to_owned(),
            title,
            task: text,
            project_id: workspace.project_id.clone(),
            workspace_id: workspace.workspace_id.clone(),
            workspace_instance_id: workspace.instance_id.clone(),
            workspace_name: workspace.name.clone(),
            profile_id: target.profile_id.clone(),
            profile_name: target.profile_name.clone(),
            agent_type: target.provider.clone(),
        };
        if let Err(error) = self
            .runtime_store
            .create_bot_assignment_with_dispatch_note(new, instructions.is_some(), Utc::now())
            .await
        {
            return failed(&refusal(&error));
        }
        let user_named = exception.is_some()
            || target
                .dispatch
                .as_ref()
                .is_some_and(|d| d.user_message_id.is_some());
        let work_type = target
            .dispatch
            .as_ref()
            .and_then(|d| d.work_type.as_deref());
        let _ = self
            .runtime_store
            .set_bot_assignment_dispatch_meta(id, user_named, work_type)
            .await;
        let about = self.message_behind(chat, None).await.unwrap_or_default();
        let mut outcome = self
            .launch_recorded_worker(Some(client_id), &bot, id, origin, target, &request)
            .await;
        #[cfg(windows)]
        if matches!(outcome, Outcome::Applied(_)) {
            self.observe_active_dispatch_disk(&workspace.path);
        }
        if matches!(outcome, Outcome::Applied(_) | Outcome::Uncertain(_)) {
            if let Err(error) = self
                .runtime_store
                .record_bot_report_format_sent(id, report_format)
                .await
            {
                tracing::warn!("report format state was not recorded: {error}");
            }
        }
        if let Outcome::Applied(receipt) | Outcome::Failed(receipt) | Outcome::Uncertain(receipt) =
            &mut outcome
        {
            if let Some(user_message) = &exception {
                receipt["userNamedAgentMessageId"] = json!(user_message);
            }
            match self.link_of_work(id).await {
                Ok(link) => receipt["link"] = json!(link),
                Err(error) => tracing::warn!("a worker start has no link: {error}"),
            }
        }
        if let Some(about) = about {
            match self.runtime_store.link_room_start(id, &about).await {
                Ok(()) => self.notice_room(None),
                Err(error) => tracing::warn!("a worker start names no message: {error}"),
            }
        }
        outcome
    }

    /// Starts a worker whose record exists, and records how that went.
    pub(super) async fn launch_recorded_worker(
        &mut self,
        client_id: Option<u64>,
        bot: &str,
        id: &str,
        origin: TitleOrigin,
        target: &WorkerTarget,
        request: &Value,
    ) -> Outcome {
        let workspace = &target.workspace;
        match self.runtime_store.bot_assignment(id).await {
            Ok(Some(item)) => self.remember_work_start(&item).await,
            _ => tracing::warn!("a new work was not found"),
        }
        let before = self.workspace_tab_ids(&workspace.workspace_id).await;
        // Without a client it is the Host that starts, as itself.
        let launched = match client_id {
            None if request.get("clientMutationId").is_some() => {
                self.launch_agent_profile_of_host(request).await
            }
            _ => self.launch_agent_profile(client_id, request).await,
        };
        let mut outcome = match launched {
            Ok(result) => self.started_worker(&workspace.workspace_id, &result),
            Err(error)
                if error.error_code()
                    == Some(super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE) =>
            {
                // No PTY was started. Leave the caller to drop the unused row.
                return Outcome::Failed(json!({
                    "code": super::peer_dispatch_shell::PROMPT_NOT_DELIVERABLE,
                    "message": error.wire_message(),
                }));
            }
            // A launch stores its tab before the Agent starts and removes it
            // when that fails. Without a new tab there is no Agent either.
            Err(error) => {
                let after = self.workspace_tab_ids(&workspace.workspace_id).await;
                if before
                    .zip(after)
                    .is_some_and(|(before, after)| after.is_subset(&before))
                {
                    tracing::warn!("a worker did not start: {error}");
                    failed("The Agent could not start. No Terminal was left behind.")
                } else {
                    uncertain("Agent launch did not return a verified receipt; inspect the workspace before retrying.")
                }
            }
        };
        self.cache_dispatched_model(&outcome, target.choice.model.as_deref())
            .await;
        if let Outcome::Applied(receipt) = &outcome {
            if let Some(tab_id) = receipt["tabId"].as_str() {
                if let Err(error) = self.mark_agent_opened_by_lead_bot(bot, tab_id).await {
                    tracing::warn!("the group-lead start was not marked: {error}");
                }
            }
        }
        if request["peerDispatch"] == true {
            if let Outcome::Applied(receipt) = &mut outcome {
                receipt["initialPromptSent"] = json!(false);
                return outcome;
            }
        }
        let message = |receipt: &Value| receipt["message"].as_str().unwrap_or("Unknown").to_owned();
        let event = match &outcome {
            Outcome::Applied(receipt) => match self.started_event(receipt) {
                Some(event) => event,
                None => BotAssignmentEvent::Uncertain {
                    error: "The Terminal closed while the Agent started.".into(),
                },
            },
            Outcome::Failed(receipt) => BotAssignmentEvent::Failed {
                error: message(receipt),
            },
            Outcome::Uncertain(receipt) => BotAssignmentEvent::Uncertain {
                error: message(receipt),
            },
            // A worker launch never waits for a Terminal write.
            Outcome::Queued(_) | Outcome::Delivered(_) => return outcome,
        };
        match self
            .runtime_store
            .advance_bot_assignment(id, event, Utc::now())
            .await
        {
            Ok((item, true)) => {
                let inferred_type = alera_core::runtime::infer_usage_work_type(
                    target
                        .dispatch
                        .as_ref()
                        .and_then(|d| d.work_type.as_deref()),
                    Some(&item.title),
                );
                let quota_view = self.cached_quota_view().await.ok();
                let canonical = alera_core::agent_descriptor::canonical_agent_id(&target.provider)
                    .unwrap_or(target.provider.as_str());
                let percents = match super::bot_quota_pacing::resolve_profile_quota_row(
                    quota_view.as_ref(),
                    canonical,
                ) {
                    super::bot_quota_pacing::ResolvedProfileAccount::Bound {
                        account_key, ..
                    } => self
                        .agent_quota_pace
                        .estimate_work(
                            &target.provider,
                            account_key,
                            target.choice.model.as_deref(),
                            target.choice.effort.as_deref(),
                            inferred_type.as_deref(),
                        )
                        .percents(),
                    super::bot_quota_pacing::ResolvedProfileAccount::Ambiguous
                    | super::bot_quota_pacing::ResolvedProfileAccount::Missing => None,
                };
                if percents.is_some() || inferred_type.is_some() {
                    if let Err(error) = self
                        .runtime_store
                        .save_work_estimate(
                            id,
                            percents.map(|(p50, _)| p50),
                            percents.map(|(_, p80)| p80),
                            inferred_type.as_deref(),
                        )
                        .await
                    {
                        tracing::warn!("work estimate was not stored: {error}");
                    }
                }
                self.announce_work(&item);
                self.name_started(&outcome, &item.title, origin).await;
            }
            Ok(_) => {}
            // It stays in preparation, which the next Host start resolves.
            Err(error) => tracing::warn!("a worker start was not recorded: {error}"),
        }
        self.notice_bot_work(bot);
        let reports = self.reports_automatically(&target.provider).await;
        if reports && matches!(outcome, Outcome::Applied(_)) {
            if let Err(error) = self.expect_bot_worker(id, Utc::now()).await {
                tracing::warn!("a new worker is not watched: {error}");
            }
        }
        if let Outcome::Applied(receipt) = &outcome {
            if let Some(session) = receipt["sessionId"].as_str() {
                self.watch_worker_folder_trust(id, session, &target.provider);
            }
            // The Bot reads it in the receipt, which settles this notice.
            self.note_shared_start(id).await;
        }
        if let Outcome::Applied(receipt) | Outcome::Failed(receipt) | Outcome::Uncertain(receipt) =
            &mut outcome
        {
            receipt["assignmentId"] = json!(id);
            let session = receipt["sessionId"].as_str().map(str::to_owned);
            self.show_agents_beside(receipt, &workspace.workspace_id, session.as_deref());
            receipt["reportsAutomatically"] = json!(reports);
            if !reports {
                receipt["reportNote"] = json!("Status Hooks are off for this Agent, so its progress is not recorded. Read its Terminal to follow it.");
            }
        }
        outcome
    }

    /// The tab of a new Agent has the name of its work.
    async fn name_started(&mut self, outcome: &Outcome, title: &str, origin: TitleOrigin) {
        let Outcome::Applied(receipt) = outcome else {
            return;
        };
        if let (Some(tab), Some(session)) =
            (receipt["tabId"].as_str(), receipt["sessionId"].as_str())
        {
            self.name_tab(tab, session, title, origin).await;
        }
    }

    fn started_worker(&self, workspace: &str, result: &Value) -> Outcome {
        match self.management_terminal_receipt(workspace, result, false) {
            Outcome::Applied(mut receipt) => {
                receipt["kind"] = json!("workerStarted");
                receipt["initialPromptSent"] = json!(true);
                receipt["note"] = json!("The Agent is starting with the task. Follow its Terminal; this does not mean the task is complete.");
                Outcome::Applied(receipt)
            }
            other => other,
        }
    }

    fn started_event(&self, receipt: &Value) -> Option<BotAssignmentEvent> {
        let session = self.sessions.get(receipt["sessionId"].as_str()?)?;
        Some(BotAssignmentEvent::Started {
            tab_id: session.tab_id.clone(),
            session_id: session.id.clone(),
            session_instance: session.instance_id(),
        })
    }

    async fn workspace_tab_ids(&self, workspace: &str) -> Option<HashSet<String>> {
        let tabs = self
            .runtime_store
            .list_workspace_tabs(workspace)
            .await
            .ok()?;
        Some(tabs.into_iter().map(|tab| tab.id).collect())
    }

    /// Whether the Agent tells Alera when it finishes a turn.
    pub(super) async fn reports_automatically(&self, agent: &str) -> bool {
        agent_descriptor(agent).is_some_and(|agent| agent.hook_strategy != AgentHookStrategy::None)
            && self
                .runtime_store
                .agent_status_hook_settings()
                .await
                .is_ok_and(|settings| settings.is_enabled(agent))
    }
}

#[cfg(windows)]
fn sample_active_disk(
    workspace: &str,
    thresholds: &std::collections::BTreeMap<String, u32>,
) -> Option<(String, u64, u32)> {
    use std::path::{Component, Prefix};
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    // The launch already accessed this path. Never enumerate or query other drives.
    let path = dunce::canonicalize(workspace).ok()?;
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let drive = format!("{}:", char::from(letter.to_ascii_uppercase()));
    let threshold = *thresholds.get(&drive)?;
    if threshold == 0 {
        return None;
    }
    use std::os::windows::ffi::OsStrExt;
    let directory: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0;
    // SAFETY: the directory is NUL-terminated and the output is valid for this call.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(directory.as_ptr()), Some(&mut available), None, None) }
        .ok()?;
    Some((drive, available, threshold))
}
