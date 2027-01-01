//! Revisioned AI Assist settings UI. Uses only the Host-owned projection,
//! and retains drafts on uncertain writes rather than guessing saved state.
use super::*;
use alera_core::native_ai_assist_contract::{
    ai_assist_agent_label, is_supported_built_in_ai_assist_agent, NativeAiAssistEdit, NativeAiAssistOperation,
    NativeAiAssistSnapshot, NativeSummaryModelTestRequest, NativeSummaryModelTestResult,
    NativeSummaryModelTestStatus, AI_ASSIST_AGENTS,
};
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_ai_assist_settings_smoke.rs"]
pub(crate) mod smoke;
use native_settings_row::{
    divided_rows, owned_listener, setting_dropdown, setting_note, setting_row, setting_switch_row,
    SettingIntegerField, SettingTextField, CONTROL_WIDTH, WIDE_CONTROL_WIDTH,
};
use alera_gpui_desktop::ai_assist_model_discovery::AiAssistModelDiscovery;
use alera_gpui_desktop::ai_assist_reasoning_draft::ReasoningModelDraft;
use alera_gpui_desktop::local_agent_detection::detect_installed_agent_cli;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group { Generation, Commit, Operation(NativeAiAssistOperation) }

impl Group {
    fn from_title(title: &str) -> Option<Self> {
        match title {
            "Generation" => Some(Self::Generation),
            "Commit Messages" => Some(Self::Commit),
            _ => NativeAiAssistOperation::ALL.into_iter().find(|operation| operation.title() == title).map(Self::Operation),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Generation => "ai-assist-generation",
            Self::Commit => "ai-assist-commit",
            Self::Operation(NativeAiAssistOperation::MergeConflicts) => "ai-assist-merge",
            Self::Operation(NativeAiAssistOperation::PullRequestDetails) => "ai-assist-pr",
            Self::Operation(NativeAiAssistOperation::ReadingDiff) => "ai-assist-diff",
            Self::Operation(NativeAiAssistOperation::WorkspaceIdentity) => "ai-assist-workspace",
            Self::Operation(NativeAiAssistOperation::AgentTitle) => "ai-assist-title",
            Self::Operation(NativeAiAssistOperation::AgentWorkReport) => "ai-assist-report",
            Self::Operation(NativeAiAssistOperation::SpeechMessage) => "ai-assist-speech",
            Self::Operation(NativeAiAssistOperation::EditorAssist) => "ai-assist-editor",
        }
    }

    fn refresh_id(self) -> &'static str {
        match self {
            Self::Generation => "ai-assist-refresh",
            Self::Commit => "ai-assist-commit-refresh",
            Self::Operation(NativeAiAssistOperation::MergeConflicts) => "ai-assist-merge-refresh",
            Self::Operation(NativeAiAssistOperation::PullRequestDetails) => "ai-assist-pr-refresh",
            Self::Operation(NativeAiAssistOperation::ReadingDiff) => "ai-assist-diff-refresh",
            Self::Operation(NativeAiAssistOperation::WorkspaceIdentity) => "ai-assist-workspace-refresh",
            Self::Operation(NativeAiAssistOperation::AgentTitle) => "ai-assist-title-refresh",
            Self::Operation(NativeAiAssistOperation::AgentWorkReport) => "ai-assist-report-refresh",
            Self::Operation(NativeAiAssistOperation::SpeechMessage) => "ai-assist-speech-refresh",
            Self::Operation(NativeAiAssistOperation::EditorAssist) => "ai-assist-editor-refresh",
        }
    }

    fn edit_id(self) -> &'static str {
        match self {
            Self::Generation => "ai-assist-edit-generation",
            Self::Commit => "ai-assist-edit-commit",
            Self::Operation(NativeAiAssistOperation::MergeConflicts) => "ai-assist-edit-merge",
            Self::Operation(NativeAiAssistOperation::PullRequestDetails) => "ai-assist-edit-pr",
            Self::Operation(NativeAiAssistOperation::ReadingDiff) => "ai-assist-edit-diff",
            Self::Operation(NativeAiAssistOperation::WorkspaceIdentity) => "ai-assist-edit-workspace",
            Self::Operation(NativeAiAssistOperation::AgentTitle) => "ai-assist-edit-title",
            Self::Operation(NativeAiAssistOperation::AgentWorkReport) => "ai-assist-edit-report",
            Self::Operation(NativeAiAssistOperation::SpeechMessage) => "ai-assist-edit-speech",
            Self::Operation(NativeAiAssistOperation::EditorAssist) => "ai-assist-edit-editor",
        }
    }

    fn allows_selection(self, agent: Option<&str>, global: &str) -> bool {
        match self {
            Self::Generation => agent.is_some_and(is_supported_built_in_ai_assist_agent),
            Self::Commit => agent.is_none() || agent.is_some_and(is_supported_built_in_ai_assist_agent),
            Self::Operation(operation) => operation.allows_selection(agent,global),
        }
    }

    fn supported(self, snapshot: &NativeAiAssistSnapshot) -> bool {
        match self { Self::Operation(operation) => snapshot.operations.contains_key(&operation), _ => true }
    }

    fn thinking_by_model<'a>(self, snapshot: &'a NativeAiAssistSnapshot, model: &str) -> Option<&'a str> {
        let values = match self {
            Self::Generation => &snapshot.selected_thinking_by_model,
            Self::Commit => &snapshot.commit_thinking_by_model,
            Self::Operation(operation) => &snapshot.operations.get(&operation)?.thinking_by_model,
        };
        values.get(model).map(String::as_str)
    }
}

/// Saved choices of one prompt, as the edit form and direct controls use them.
struct SavedSelection {
    agent: Option<String>,
    model: String,
    effective_model: Option<String>,
    instructions: String,
}

impl SavedSelection {
    fn read(group: Group, snapshot: &NativeAiAssistSnapshot) -> Option<Self> {
        Some(match group {
            Group::Generation => {
                let model = snapshot.selected_model_by_agent.get(&snapshot.agent).cloned().unwrap_or_default();
                Self {
                    agent: Some(snapshot.agent.clone()), effective_model: Some(model.clone()), model,
                    instructions: String::new(),
                }
            }
            Group::Commit => Self {
                agent: snapshot.commit_agent.clone(),
                model: snapshot.commit_model.clone().unwrap_or_default(),
                effective_model: snapshot.effective_commit_model().map(str::to_owned),
                instructions: snapshot.commit_instructions.clone(),
            },
            Group::Operation(operation) => {
                let config = snapshot.operations.get(&operation)?;
                let fallback = snapshot.operation_uses_fallback(operation);
                Self {
                    agent: if fallback {
                        Some(snapshot.effective_operation_agent(operation).to_owned())
                    } else if operation.diff_only() && config.agent.as_deref() == Some("custom") {
                        None
                    } else {
                        config.agent.clone()
                    },
                    model: if fallback { String::new() } else { config.model.clone().unwrap_or_default() },
                    effective_model: snapshot.effective_operation_model(operation).map(str::to_owned),
                    instructions: config.instructions.clone(),
                }
            }
        })
    }
}

/// One control changed on the page. The Host saves a prompt as a whole, so
/// the other saved choices of the same prompt go with it.
enum DirectChange { Agent(Option<String>), Model(String), Thinking(String), Timeout(u64) }

fn direct_edit(
    group: Group,
    snapshot: &NativeAiAssistSnapshot,
    change: DirectChange,
) -> Option<NativeAiAssistEdit> {
    let saved = SavedSelection::read(group, snapshot)?;
    let (mut agent, mut model) = (saved.agent, saved.model);
    let mut timeout_seconds = snapshot.timeout_seconds;
    let mut chosen_thinking = None;
    match change {
        DirectChange::Agent(next) => {
            // One provider's model must not be sent to another provider.
            model = match (group, next.as_deref()) {
                (Group::Generation, Some(next)) =>
                    snapshot.selected_model_by_agent.get(next).cloned().unwrap_or_default(),
                _ => String::new(),
            };
            agent = next;
        }
        DirectChange::Model(next) => model = next,
        DirectChange::Thinking(next) => chosen_thinking = Some(next),
        DirectChange::Timeout(next) => timeout_seconds = next,
    }
    if !group.allows_selection(agent.as_deref(), &snapshot.agent) { return None; }
    let effective = if !model.is_empty() {
        Some(model.as_str())
    } else if group == Group::Generation {
        None
    } else {
        snapshot.selected_model_by_agent
            .get(agent.as_deref().unwrap_or(&snapshot.agent)).map(String::as_str)
            .filter(|model| !model.is_empty())
    };
    let thinking = match (effective, chosen_thinking) {
        (None, _) => String::new(),
        (Some(_), Some(next)) => next,
        (Some(model), None) => group.thinking_by_model(snapshot, model).unwrap_or("").to_owned(),
    };
    Some(match group {
        Group::Generation => NativeAiAssistEdit::Generation { agent: agent?, model, thinking, timeout_seconds },
        Group::Commit => NativeAiAssistEdit::Commit { agent, model, thinking, instructions: saved.instructions },
        Group::Operation(target) => NativeAiAssistEdit::Operation {
            target, agent, model, thinking, instructions: saved.instructions,
        },
    })
}

/// Reasoning levels Classic offers for an agent and its effective model.
fn reasoning_levels(agent: &str, model: Option<&str>) -> &'static [(&'static str, &'static str)] {
    static LEVELS: [(&str, &str); 5] = [
        ("low", "Low"), ("medium", "Medium"), ("high", "High"), ("xhigh", "Extra High"), ("max", "Max"),
    ];
    match (agent, model) {
        (_, None) => &[],
        ("amp", Some("large" | "deep")) => &LEVELS[..3],
        ("amp", _) => &[],
        _ => &LEVELS,
    }
}

struct Draft {
    group: Group,
    revision: i64,
    agent: Option<String>,
    reasoning_model: ReasoningModelDraft,
}

pub(super) struct AiAssistSettingsUi {
    snapshot: Option<NativeAiAssistSnapshot>,
    busy: bool,
    ticket: u64,
    status: String,
    draft: Option<Draft>,
    model: Entity<QuickOpenInput>,
    thinking: Entity<QuickOpenInput>,
    timeout: Entity<QuickOpenInput>,
    instructions: Entity<QuickOpenInput>,
    model_discovery: AiAssistModelDiscovery,
    summary_test_running: Option<NativeSummaryModelTestRequest>,
    summary_test_result: Option<NativeSummaryModelTestResult>,
    /// Whether the editor assistant acts without asking. The Host keeps it,
    /// and an older one has no such setting.
    editor_assist_unasked: Option<bool>,
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    smoke_bridge: Option<RuntimeCliBridge>,
}

impl AiAssistSettingsUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let model = cx.new(|cx| QuickOpenInput::with_placeholder("Model ID", cx));
        cx.observe(&model, |view, _, cx| { view.sync_ai_assist_reasoning_model(cx); }).detach();
        Self {
            snapshot: None, busy: false, ticket: 0, status: String::new(), draft: None,
            model,
            thinking: cx.new(|cx| QuickOpenInput::with_placeholder("Reasoning", cx)),
            timeout: cx.new(|cx| QuickOpenInput::with_placeholder("Timeout in seconds", cx)),
            instructions: cx.new(QuickOpenInput::text_action_prompt),
            model_discovery: AiAssistModelDiscovery::default(),
            summary_test_running: None, summary_test_result: None,
            editor_assist_unasked: None,
            #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
            smoke_bridge: None,
        }
    }

    /// The production UI discovers the same running local Host as Classic.
    /// Only opt-in debug smoke can inject its own isolated Host bridge.
    fn bridge_override(&self) -> Option<RuntimeCliBridge> {
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        { self.smoke_bridge.clone() }
        #[cfg(not(all(feature = "workbench-graph-smoke", debug_assertions)))]
        { None }
    }
}

impl Workbench {
    pub(super) fn refresh_ai_assist_settings(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy || state.draft.is_some() { return; }
        state.busy = true;
        state.ticket = state.ticket.wrapping_add(1);
        let ticket = state.ticket;
        state.status.clear();
        let bridge = state.bridge_override();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let bridge = bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?;
                let snapshot = bridge.ai_assist_settings()?;
                let unasked = bridge.management_relay()
                    .request("editorAssistant", serde_json::json!({}))
                    .ok()
                    .and_then(|answer| answer["autoAllow"].as_bool());
                Ok::<_, std::io::Error>((snapshot, unasked))
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.ai_assist_settings;
                if state.ticket != ticket { return; }
                state.busy = false;
                match result {
                    Ok((snapshot, unasked)) => {
                        state.snapshot = Some(snapshot);
                        state.editor_assist_unasked = unasked;
                    }
                    Err(error) => {
                        state.snapshot = None;
                        state.status = format!("AI Assist settings unavailable: {error}");
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn set_editor_assist_unasked(&mut self, allow: bool, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        state.editor_assist_unasked = Some(allow);
        state.status.clear();
        let bridge = state.bridge_override();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?
                    .management_relay()
                    .request("editorAssistant", serde_json::json!({"autoAllow": allow}))
            }).await;
            if let Err(error) = result {
                let _ = owner.update(cx, |view, cx| {
                    let state = &mut view.ai_assist_settings;
                    state.editor_assist_unasked = Some(!allow);
                    state.status = format!("AI Assist settings unavailable: {error}");
                    cx.notify();
                });
            }
        }).detach();
    }

    fn apply_ai_assist_edit(&mut self, edit: NativeAiAssistEdit, cx: &mut Context<Self>) {
        self.apply_ai_assist_edits(vec![edit], cx);
    }

    pub(super) fn ai_assist_settings_idle(&self) -> bool {
        let state = &self.ai_assist_settings;
        !state.busy && state.draft.is_none() && state.snapshot.is_some()
    }

    fn change_ai_assist(&mut self, group: Group, change: DirectChange, cx: &mut Context<Self>) {
        if !self.ai_assist_settings_idle() { return; }
        let edit = self.ai_assist_settings.snapshot.as_ref()
            .and_then(|snapshot| direct_edit(group, snapshot, change));
        if let Some(edit) = edit { self.apply_ai_assist_edit(edit, cx); }
    }

    /// Each edit names the revision the previous one produced, so a change
    /// from another window still stops the sequence.
    pub(super) fn apply_ai_assist_edits(&mut self, edits: Vec<NativeAiAssistEdit>, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy || self.settings_section.as_deref() != Some("aiAssist") { return; }
        let Some(snapshot) = state.snapshot.as_ref() else { return; };
        let revision = snapshot.revision;
        if state.draft.as_ref().is_some_and(|draft| draft.revision != revision) { return; }
        state.busy = true;
        state.ticket = state.ticket.wrapping_add(1);
        let ticket = state.ticket;
        state.status.clear();
        let bridge = state.bridge_override();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let bridge = bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?;
                let mut saved = Err(std::io::Error::other("No AI Assist change"));
                let mut revision = revision;
                for edit in &edits {
                    let snapshot = bridge.edit_ai_assist_settings(revision, edit)?;
                    revision = snapshot.revision;
                    saved = Ok(snapshot);
                }
                saved
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.ai_assist_settings;
                if state.ticket != ticket { return; }
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.snapshot = Some(snapshot);
                        state.draft = None;
                        state.model_discovery.invalidate();
                        for input in [&state.model, &state.thinking, &state.timeout, &state.instructions] {
                            input.update(cx, |input, cx| input.clear(cx));
                        }
                    }
                    Err(error) => {
                        state.snapshot = None;
                        state.model_discovery.invalidate();
                        state.status = format!("Save not confirmed: {error}. Cancel draft and refresh before retrying.");
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    /// Explicitly requested synthetic inference, with no work-report content.
    /// A running test is not silently retried or advertised as cancelled.
    fn start_summary_model_test(&mut self, cx: &mut Context<Self>) {
        let state=&mut self.ai_assist_settings;
        if state.busy || state.draft.is_some() || state.summary_test_running.is_some()
            || self.settings_section.as_deref()!=Some("aiAssist") { return; }
        let Some(snapshot)=state.snapshot.as_ref() else {return;};
        let Some(request)=snapshot.summary_model_test_request() else {return;};
        let timeout=snapshot.timeout_seconds;
        let bridge=state.bridge_override();
        state.summary_test_result=None;
        state.summary_test_running=Some(request.clone());
        cx.notify();
        cx.spawn(async move |owner,cx| {
            let worker_request=request.clone();
            let result=cx.background_spawn(async move {
                bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?.test_summary_model(&worker_request,timeout)
            }).await;
            let _=owner.update(cx,|view,cx| {
                let state=&mut view.ai_assist_settings;
                if state.summary_test_running.as_ref()!=Some(&request) {return;}
                state.summary_test_running=None;
                // Discard results when the visible saved snapshot has changed.
                if state.snapshot.as_ref().and_then(NativeAiAssistSnapshot::summary_model_test_request).as_ref()==Some(&request) {
                    state.summary_test_result=Some(result.unwrap_or_else(|_|NativeSummaryModelTestResult{
                        request,status:NativeSummaryModelTestStatus::Failed,elapsed_ms:0,
                    }));
                }
                cx.notify();
            });
        }).detach();
    }

    fn render_summary_model_test(&self,cx:&mut Context<Self>)->gpui::AnyElement {
        let state=&self.ai_assist_settings;
        let identity=state.snapshot.as_ref().and_then(NativeAiAssistSnapshot::summary_model_test_request);
        let ready=identity.is_some() && !state.busy && state.draft.is_none() && state.summary_test_running.is_none();
        let locale=self.settings_menu_locale;
        let refresh=!state.busy && state.draft.is_none();
        let label=tr(locale,if state.summary_test_running.is_some() {"Testing…"}else{"Test Model"});
        let mut row=setting_row(tr(locale,"Test Summary Model"),
            tr(locale,"Verify the saved agent, login and model through Runtime Host using a synthetic prompt. Uses model quota but sends no work reports."),
            CONTROL_WIDTH,
            div().flex().gap_1()
                .child(native_components::graph_review_action("ai-assist-report-refresh",refresh,
                    native_components::compact_action("ai-assist-report-refresh",tr(locale,"Refresh"),refresh)
                        .on_click(cx.listener(|view,_,_,cx|view.refresh_ai_assist_settings(cx)))))
                .child(native_components::graph_review_action("ai-assist-test-summary-model",ready,
                    native_components::compact_action("ai-assist-test-summary-model",label,ready)
                        .on_click(cx.listener(|view,_,_,cx|view.start_summary_model_test(cx))))));
        if let Some(result)=state.summary_test_result.as_ref().filter(|r|Some(&r.request)==identity.as_ref()) {
            row=row.child(setting_note(if result.status==NativeSummaryModelTestStatus::Passed {
                format!("{} · {:.2}s",tr(locale,"Passed"),result.elapsed_ms as f64/1000.0)
            } else { tr(locale,result.status.message()) }));
        }
        row.into_any_element()
    }

    fn begin_ai_assist_draft(&mut self, group: Group, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy || state.draft.is_some() { return; }
        let Some(snapshot) = state.snapshot.as_ref() else { return; };
        let Some(saved) = SavedSelection::read(group, snapshot) else { return; };
        let effective_model = saved.effective_model.as_deref();
        let thinking = effective_model.and_then(|m| group.thinking_by_model(snapshot,m)).unwrap_or("");
        if !state.model.update(cx, |input,cx| input.set_query(&saved.model,cx))
            || !state.thinking.update(cx, |input,cx| input.set_query(thinking,cx))
            || !state.timeout.update(cx, |input,cx| input.set_query(&snapshot.timeout_seconds.to_string(),cx))
            || !state.instructions.update(cx, |input,cx| input.set_query(&saved.instructions,cx)) {
            state.status = "This text is too long to edit here. Edit it in the Classic app.".into();
            cx.notify();
            return;
        }
        state.model_discovery.invalidate();
        state.draft = Some(Draft {
            group, revision: snapshot.revision,
            reasoning_model: ReasoningModelDraft::new(effective_model),
            agent: saved.agent,
        });
        cx.notify();
    }

    /// Keep reasoning scoped to the effective model even for IDs edited
    /// directly in the input instead of selected from CLI discovery.
    fn sync_ai_assist_reasoning_model(&mut self, cx: &mut Context<Self>) -> bool {
        let state = &mut self.ai_assist_settings;
        if state.busy || self.settings_section.as_deref() != Some("aiAssist")
            || state.model.read(cx).composing() || state.thinking.read(cx).composing() {
            return false;
        }
        let (Some(draft), Some(snapshot)) = (state.draft.as_mut(), state.snapshot.as_ref()) else {
            return false;
        };
        if draft.revision != snapshot.revision { return false; }
        let group = draft.group;
        let inherited_model = (group != Group::Generation).then(|| {
            let agent = draft.agent.as_deref().unwrap_or(&snapshot.agent);
            snapshot.selected_model_by_agent.get(agent).map(String::as_str)
        }).flatten();
        let Some(reasoning) = draft.reasoning_model.rebind(
            state.model.read(cx).query(), inherited_model,
            |model| group.thinking_by_model(snapshot, model),
        ) else { return false; };
        if state.thinking.read(cx).query() != reasoning {
            state.thinking.update(cx, |input, cx| {
                if !input.set_query(&reasoning, cx) { input.clear(cx); }
            });
        }
        cx.notify();
        true
    }

    fn choose_ai_assist_draft_agent(&mut self, agent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy { return; }
        let (Some(draft), Some(snapshot)) = (state.draft.as_mut(), state.snapshot.as_ref()) else { return; };
        if draft.agent == agent { return; }
        for input in [&state.model, &state.thinking] {
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return;
            }
        }
        let effective = agent.as_deref().unwrap_or(&snapshot.agent);
        if let Group::Operation(operation) = draft.group {
            if !operation.allows_selection(agent.as_deref(), &snapshot.agent) { return; }
        }
        let model = match draft.group {
            Group::Generation => snapshot.selected_model_by_agent.get(effective).map(String::as_str).unwrap_or(""),
            // Changing an operation provider must not carry the old
            // provider's explicit model into the new provider.
            Group::Commit | Group::Operation(_) => "",
        };
        if state.model.update(cx, |input,cx| input.set_query(model,cx)) {
            draft.agent = agent;
            state.model_discovery.invalidate();
            self.sync_ai_assist_reasoning_model(cx);
        }
        cx.notify();
    }

    fn cancel_ai_assist_draft(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy { return; }
        state.draft = None;
        state.model_discovery.invalidate();
        for input in [&state.model, &state.thinking, &state.timeout, &state.instructions] {
            input.update(cx, |input,cx| input.clear(cx));
        }
        cx.notify();
    }

    fn discover_ai_assist_models(&mut self, cx: &mut Context<Self>) {
        let state=&mut self.ai_assist_settings;
        if state.busy || self.settings_section.as_deref()!=Some("aiAssist") { return; }
        let (Some(draft),Some(snapshot))=(state.draft.as_ref(),state.snapshot.as_ref()) else { return; };
        if draft.revision!=snapshot.revision || !draft.group.allows_selection(draft.agent.as_deref(),&snapshot.agent) { return; }
        let agent=draft.agent.as_deref().unwrap_or(&snapshot.agent).to_owned();
        if discovery_arguments(&agent,ManagedChoiceKind::Models).is_none() { return; }
        let Some(request)=state.model_discovery.begin(agent) else { return; };
        let paths=self.native_settings.agent_executable_paths.clone().into_iter().collect::<HashMap<_,_>>();
        cx.notify();
        cx.spawn(async move |owner,cx| {
            let worker_request=request.clone();
            let result=cx.background_spawn(async move {
                let installed=detect_installed_agent_cli(&worker_request.agent,&paths)
                    .ok_or_else(||std::io::Error::new(std::io::ErrorKind::NotFound,"Selected Agent CLI is not installed or its executable path is invalid"))?;
                discover_choices(&installed,ManagedChoiceKind::Models)
            }).await;
            let _=owner.update(cx,|view,cx| {
                let state=&mut view.ai_assist_settings;
                let current=state.draft.as_ref().zip(state.snapshot.as_ref())
                    .is_some_and(|(draft,snapshot)| draft.revision==snapshot.revision
                        && draft.agent.as_deref().unwrap_or(&snapshot.agent)==request.agent);
                if !current || view.settings_section.as_deref()!=Some("aiAssist") {
                    state.model_discovery.invalidate();
                }
                state.model_discovery.finish(&request,result);
                cx.notify();
            });
        }).detach();
    }

    fn select_discovered_ai_assist_model(&mut self, model: &str, window:&mut Window, cx:&mut Context<Self>) {
        let state=&mut self.ai_assist_settings;
        if state.busy || self.settings_section.as_deref()!=Some("aiAssist") || !state.model_discovery.contains(model) { return; }
        let (Some(draft),Some(snapshot))=(state.draft.as_ref(),state.snapshot.as_ref()) else { return; };
        if draft.revision!=snapshot.revision || state.model.read(cx).query()==model { return; }
        // Do not carry reasoning for one model to another or erase active IME.
        for input in [&state.model,&state.thinking] {
            if !input.update(cx,|input,cx|input.form_action_ready(window,cx)) {
                state.status="Finish the text input before selecting a model.".into();
                cx.notify();
                return;
            }
        }
        if state.model.update(cx,|input,cx|input.set_query(model,cx)) {
            self.sync_ai_assist_reasoning_model(cx);
        }
        cx.notify();
    }

    fn render_ai_assist_model_discovery(&self, cx:&mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state=&self.ai_assist_settings;
        let discovery=&state.model_discovery;
        let agent=state.draft.as_ref().zip(state.snapshot.as_ref())
            .filter(|(draft,snapshot)|draft.group.allows_selection(draft.agent.as_deref(),&snapshot.agent))
            .map(|(draft,snapshot)|draft.agent.as_deref().unwrap_or(&snapshot.agent));
        let can_discover=agent.is_some_and(|agent|discovery_arguments(agent,ManagedChoiceKind::Models).is_some());
        let mut panel=div().flex().flex_col().gap_1();
        if can_discover {
            panel=panel.child(div().flex().items_center().gap_2()
                .child(native_components::graph_review_action("ai-assist-refresh-models",!discovery.busy()&&!state.busy,
                    native_components::compact_action("ai-assist-refresh-models",tr(self.settings_menu_locale,if discovery.busy() {"Discovering…"} else {"Refresh Models"}),!discovery.busy()&&!state.busy)
                        .on_click(cx.listener(|view,_,_,cx|view.discover_ai_assist_models(cx)))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(self.settings_menu_locale,"Read from the installed agent CLI."))));
        } else if agent.is_some() {
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(self.settings_menu_locale,"This agent has no model list command. Enter an exact model ID or use its default.")));
        }
        if !discovery.status().is_empty() {
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &discovery.status())));
        }
        if discovery.count()>0 {
            let mut choices=div().flex().flex_wrap().gap_1();
            let selected=state.model.read(cx).query();
            for (i,model) in discovery.visible().iter().enumerate() {
                let value=model.clone();
                let probe=if i==0 {"ai-assist-detected-first"}else if i==1 {"ai-assist-detected-second"}else{"ai-assist-detected-other"};
                choices=choices.child(native_components::graph_review_action(probe,!state.busy&&state.snapshot.is_some(),
                    native_components::choice_button(format!("ai-assist-detected-{}-{i}",discovery.page()),model.clone(),selected==model,!state.busy&&state.snapshot.is_some())
                        .on_click(cx.listener(move |view,_,window,cx|view.select_discovered_ai_assist_model(&value,window,cx)))));
            }
            panel=panel.child(choices);
            if discovery.pages()>1 {
                panel=panel.child(div().flex().items_center().gap_2()
                    .child(native_components::graph_review_action("ai-assist-model-prev",discovery.page()>0,
                        native_components::compact_action("ai-assist-model-prev",tr(self.settings_menu_locale,"Previous"),discovery.page()>0)
                            .on_click(cx.listener(|view,_,_,cx|{view.ai_assist_settings.model_discovery.turn_page(-1);cx.notify();}))))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} / {}",discovery.page()+1,discovery.pages())))
                    .child(native_components::graph_review_action("ai-assist-model-next",discovery.page()+1<discovery.pages(),
                        native_components::compact_action("ai-assist-model-next",tr(self.settings_menu_locale,"Next"),discovery.page()+1<discovery.pages())
                            .on_click(cx.listener(|view,_,_,cx|{view.ai_assist_settings.model_discovery.turn_page(1);cx.notify();})))));
            }
        }
        panel.into_any_element()
    }

    fn save_ai_assist_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy { return; }
        let (Some(draft), Some(snapshot)) = (state.draft.as_ref(), state.snapshot.as_ref()) else { return; };
        if draft.revision != snapshot.revision { return; }
        let extra = match draft.group { Group::Generation => &state.timeout, Group::Commit | Group::Operation(_) => &state.instructions };
        for input in [&state.model, &state.thinking, extra] {
            if !input.update(cx, |input,cx| input.form_action_ready(window,cx)) {
                state.status = "Finish the text input before saving.".into();
                cx.notify();
                return;
            }
        }
        // A model change that arrives on this same frame must never submit
        // the previous model's reasoning before the form has repainted.
        if self.sync_ai_assist_reasoning_model(cx) { return; }
        let state = &mut self.ai_assist_settings;
        let (Some(draft), Some(snapshot)) = (state.draft.as_ref(), state.snapshot.as_ref()) else { return; };
        let model = state.model.read(cx).query().trim().to_owned();
        let thinking = state.thinking.read(cx).query().trim().to_owned();
        if !draft.group.allows_selection(draft.agent.as_deref(),&snapshot.agent) {
            state.status="Choose a supported agent before saving.".into();
            cx.notify();
            return;
        }
        if let Group::Operation(operation)=draft.group {
            if !operation.allows_reasoning(&thinking) {
                state.status="Select a supported reasoning level for Agent Work Reports.".into();
                cx.notify();
                return;
            }
        }
        let edit = match draft.group {
            Group::Generation => {
                let Some(agent) = draft.agent.clone().filter(|a| AI_ASSIST_AGENTS.contains(&a.as_str()) && a != "custom") else {
                    state.status = "Select a built-in agent.".into(); cx.notify(); return;
                };
                let Ok(timeout_seconds) = state.timeout.read(cx).query().trim().parse::<u64>() else {
                    state.status = "Enter a timeout between 10 and 600 seconds.".into(); cx.notify(); return;
                };
                if !(10..=600).contains(&timeout_seconds) {
                    state.status = "Enter a timeout between 10 and 600 seconds.".into(); cx.notify(); return;
                }
                NativeAiAssistEdit::Generation { agent, model, thinking, timeout_seconds }
            }
            Group::Commit => NativeAiAssistEdit::Commit {
                agent: draft.agent.clone(), model, thinking,
                instructions: state.instructions.read(cx).query().to_owned(),
            },
            Group::Operation(target) => NativeAiAssistEdit::Operation {
                target, agent: draft.agent.clone(), model, thinking,
                instructions: state.instructions.read(cx).query().to_owned(),
            },
        };
        self.apply_ai_assist_edit(edit, cx);
    }

    pub(super) fn render_ai_assist_settings_row(&self, title: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = &self.ai_assist_settings;
        let Some(group) = Group::from_title(title) else { return div().into_any_element(); };
        let locale = self.settings_menu_locale;
        let generation = group == Group::Generation;
        let ready = !state.busy && state.draft.is_none();
        let id = group.id();
        let supported = state.snapshot.as_ref().is_some_and(|s| group.supported(s));
        let mut rows = Vec::<gpui::AnyElement>::new();
        if let Some(snapshot) = state.snapshot.as_ref() {
            if generation {
                rows.push(setting_switch_row("ai-assist-enabled", tr(locale,"Enable AI Assist"),
                    tr(locale,"Generate text for source control, workspaces, and agent conversations."),
                    snapshot.enabled, ready, cx.listener(|view,next:&bool,_,cx| {
                        if view.ai_assist_settings.draft.is_none() {
                            view.apply_ai_assist_edit(NativeAiAssistEdit::SetEnabled{enabled:*next},cx);
                        }
                    })).into_any_element());
                rows.push(setting_switch_row("ai-assist-auto-titles", tr(locale,"Auto-Generate Agent Titles"),
                    tr(locale,"Name new agent conversations from their first prompt or recent context."),
                    snapshot.auto_generate_agent_titles, ready, cx.listener(|view,next:&bool,_,cx| {
                        if view.ai_assist_settings.draft.is_none() {
                            view.apply_ai_assist_edit(NativeAiAssistEdit::SetAutoTitles{enabled:*next},cx);
                        }
                    })).into_any_element());
            }
            if group == Group::Operation(NativeAiAssistOperation::AgentWorkReport) {
                rows.push(setting_switch_row("ai-assist-auto-reports", tr(locale,"Auto-Summarize Agent Work Reports"),
                    tr(locale,"Send completed model replies to Codex, Claude, Pi or Vibe. Off by default; existing summaries are retained when disabled. Original replies stay in history."),
                    snapshot.auto_summarize_agent_reports, ready, cx.listener(|view,next:&bool,_,cx| {
                        if view.ai_assist_settings.draft.is_none() {
                            view.apply_ai_assist_edit(NativeAiAssistEdit::SetAutoReports{enabled:*next},cx);
                        }
                    })).into_any_element());
            }
            if group == Group::Operation(NativeAiAssistOperation::EditorAssist) {
                if let Some(unasked) = state.editor_assist_unasked {
                    rows.push(setting_switch_row("ai-assist-editor-unasked", tr(locale,"Do Not Ask Each Time"),
                        tr(locale,"While this is on, the editor assistant changes files and runs commands without asking first."),
                        unasked, ready, cx.listener(|view,next:&bool,_,cx| {
                            view.set_editor_assist_unasked(*next,cx);
                        })).into_any_element());
                }
            }
            if let Some(saved) = SavedSelection::read(group, snapshot) {
                self.push_ai_assist_selection_rows(group, snapshot, &saved, ready, &mut rows, cx);
            } else {
                rows.push(div().p_4().child(setting_note(tr(locale,
                    "The running Runtime Host does not offer this option. Update Alera's runtime."))).into_any_element());
            }
        } else {
            // Loading or failed: keep one way to try again on every group.
            let detail = if state.busy { tr(locale,"Loading...") }
                else if state.status.is_empty() { tr(locale,"Settings unavailable") }
                else { native_settings_row::setting_status(locale,&state.status) };
            rows.push(setting_row(tr(locale,title), detail, CONTROL_WIDTH,
                native_components::graph_review_action(group.refresh_id(), ready,
                    native_components::compact_action(format!("{id}-refresh"),tr(locale,"Refresh"),ready)
                        .on_click(cx.listener(|view,_,_,cx| view.refresh_ai_assist_settings(cx)))))
                .into_any_element());
        }
        let mut panel = divided_rows(rows).id(id);
        if state.snapshot.is_some() && !state.status.is_empty()
            && state.draft.as_ref().map_or(generation, |draft| draft.group == group) {
            panel = panel.child(div().px_4().pb_4().child(setting_note(native_settings_row::setting_status(locale,&state.status))));
        }
        if let Some(draft) = state.draft.as_ref().filter(|d| d.group==group && !state.busy) {
            let valid_selection=state.snapshot.as_ref().is_some_and(|s|group.allows_selection(draft.agent.as_deref(),&s.agent));
            let options: Vec<Option<&str>> = match group {
                Group::Generation => AI_ASSIST_AGENTS.iter().copied().filter(|a| *a!="custom").map(Some).collect(),
                Group::Commit => std::iter::once(None)
                    .chain(AI_ASSIST_AGENTS.iter().copied().filter(|a| *a != "custom").map(Some))
                    .collect(),
                Group::Operation(operation) => {
                    let mut choices = Vec::new();
                    if state.snapshot.as_ref().is_some_and(|s| operation.allows_inheritance(&s.agent)) {
                        choices.push(None);
                    }
                    choices.extend(AI_ASSIST_AGENTS.iter().copied().filter(|a| operation.allows_agent(a)).map(Some));
                    choices
                }
            };
            let mut agents = div().flex().flex_wrap().gap_1();
            for (index, option) in options.into_iter().enumerate() {
                let selected = draft.agent.as_deref() == option;
                let value = option.map(str::to_owned);
                let probe = match option {
                    None => "ai-assist-agent-inherit",
                    Some("codex") => "ai-assist-agent-codex",
                    Some("claude") => "ai-assist-agent-claude",
                    Some("copilot") => "ai-assist-agent-copilot",
                    Some("cursor") => "ai-assist-agent-cursor",
                    Some("agy") => "ai-assist-agent-agy",
                    Some("opencode") => "ai-assist-agent-opencode",
                    Some("opencode2") => "ai-assist-agent-opencode2",
                    Some("pi") => "ai-assist-agent-pi",
                    Some("amp") => "ai-assist-agent-amp",
                    Some("grok") => "ai-assist-agent-grok",
                    Some("devin") => "ai-assist-agent-devin",
                    Some("vibe") => "ai-assist-agent-vibe",
                    _ => "ai-assist-agent-fx",
                };
                agents = agents.child(native_components::graph_review_action(probe, supported,
                    native_components::choice_button(
                        format!("{id}-agent-{index}"),
                        option.map_or_else(|| tr(locale,"Inherit"), |agent| ai_assist_agent_label(agent).to_owned()), selected, supported)
                        .on_click(cx.listener(move |view,_,window,cx| view.choose_ai_assist_draft_agent(value.clone(),window,cx)))));
            }
            let form = div().m_4().p_3().rounded_md().border_1().border_color(rgb(BORDER)).flex().flex_col().gap_2()
                .child(div().text_sm().child(tr(locale,"Agent"))).child(agents)
                .when(state.snapshot.is_some() && !valid_selection,|form|form.child(div().text_xs().text_color(rgb(MUTED))
                    .child(tr(locale,"Choose a supported agent before saving."))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,if generation {"Model ID. Leave blank for the provider default."} else {"Model override. Leave blank to inherit."})))
                .child(state.model.clone())
                .child(self.render_ai_assist_model_discovery(cx))
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,if group==Group::Operation(NativeAiAssistOperation::AgentWorkReport) {"Reasoning: off, on, none, minimal, low, medium, high, xhigh, max or default. Leave blank to inherit."} else {"Reasoning: low, medium, high, xhigh or max. Leave blank to inherit."})))
                .child(state.thinking.clone());
            panel = panel.child(form.when(generation,|form| form.child(div().text_xs().child(tr(locale,"Timeout (10 to 600 seconds)"))).child(state.timeout.clone()))
                .when(!generation,|form| form.child(div().text_xs().child(tr(locale,"Instructions. Leave blank for the default."))).child(state.instructions.clone()))
                .child(div().flex().gap_2()
                    .child(native_components::graph_review_action("ai-assist-save",valid_selection,
                        native_components::compact_action("ai-assist-save",tr(locale,"Save"),valid_selection)
                            .on_click(cx.listener(|view,_,window,cx| view.save_ai_assist_draft(window,cx)))))
                    .child(native_components::graph_review_action("ai-assist-cancel",true,
                        native_components::compact_action("ai-assist-cancel",tr(locale,"Cancel"),true)
                            .on_click(cx.listener(|view,_,_,cx| view.cancel_ai_assist_draft(cx)))))));
        }
        panel.into_any_element()
    }

    fn push_ai_assist_selection_rows(
        &self,
        group: Group,
        snapshot: &NativeAiAssistSnapshot,
        saved: &SavedSelection,
        ready: bool,
        rows: &mut Vec<gpui::AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let id = group.id();
        let generation = group == Group::Generation;
        let label = |agent: &str| {
            if agent == "custom" { tr(locale, "Custom Command") } else { ai_assist_agent_label(agent).to_owned() }
        };
        let effective_agent = saved.agent.as_deref().unwrap_or(&snapshot.agent).to_owned();
        let built_in = is_supported_built_in_ai_assist_agent(&effective_agent);
        // An empty value stands for the global agent.
        let mut agents = Vec::<(String, gpui::SharedString)>::new();
        if group.allows_selection(None, &snapshot.agent) {
            agents.push((String::new(), format!("{} ({})", tr(locale, "Global"), label(&snapshot.agent)).into()));
        }
        agents.extend(AI_ASSIST_AGENTS.iter().copied()
            .filter(|agent| group.allows_selection(Some(*agent), &snapshot.agent))
            .map(|agent| (agent.to_owned(), gpui::SharedString::from(label(agent)))));
        let agent_text = if generation { "CLI used for AI Assist jobs." }
            else { "Override the global agent for this prompt." };
        let mut agent_row = setting_row(tr(locale, "Agent"), tr(locale, agent_text), CONTROL_WIDTH,
            setting_dropdown(format!("{id}-agent"), saved.agent.as_deref().unwrap_or(""), agents, ready,
                cx.listener(move |view, value: &str, _, cx| {
                    let agent = (!value.is_empty()).then(|| value.to_owned());
                    view.change_ai_assist(group, DirectChange::Agent(agent), cx);
                })));
        let note = match group {
            Group::Generation if snapshot.agent == "custom" =>
                Some("The saved custom command is kept. Edit it in the Classic app."),
            Group::Operation(operation) if snapshot.operation_uses_fallback(operation) =>
                Some("This prompt needs a read-only agent, so Codex is used until you choose one."),
            Group::Operation(NativeAiAssistOperation::AgentWorkReport)
                if !snapshot.operation_agent_available(NativeAiAssistOperation::AgentWorkReport) =>
                Some("Reports unavailable: choose Codex, Claude, Pi or Vibe. No fallback provider will receive reports."),
            Group::Operation(NativeAiAssistOperation::SpeechMessage)
                if !snapshot.operation_agent_available(NativeAiAssistOperation::SpeechMessage) =>
                Some("Speech processing requires a built-in agent; custom commands are not supported."),
            _ => None,
        };
        if let Some(note) = note { agent_row = agent_row.child(setting_note(tr(locale, note))); }
        rows.push(agent_row.into_any_element());

        let model_field = SettingTextField::new(format!("{id}-model-{effective_agent}"), saved.model.clone(),
            tr(locale, if generation { "Provider default" } else { "Global model" }), ready && built_in,
            owned_listener(cx, move |view, model: String, _, cx| {
                view.change_ai_assist(group, DirectChange::Model(model), cx);
            }));
        let edit_button = native_components::graph_review_action(group.edit_id(), ready,
            native_components::compact_action(format!("{id}-edit"), tr(locale, "Edit"), ready)
                .on_click(cx.listener(move |view, _, _, cx| view.begin_ai_assist_draft(group, cx))));
        let model_text = if generation { "Model used by the selected agent." }
            else { "Override the global model for this prompt." };
        let (model_control, instructions_button) = if generation {
            (div().w_full().flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().child(model_field)).child(edit_button).into_any_element(), None)
        } else {
            (model_field.into_any_element(), Some(edit_button))
        };
        rows.push(setting_row(tr(locale, "Model"), tr(locale, model_text),
            if generation { WIDE_CONTROL_WIDTH } else { CONTROL_WIDTH }, model_control).into_any_element());

        let effective_model = saved.effective_model.as_deref().filter(|model| !model.is_empty());
        let levels = reasoning_levels(&effective_agent, effective_model);
        let thinking = effective_model.and_then(|model| group.thinking_by_model(snapshot, model)).unwrap_or("");
        rows.push(setting_row(tr(locale, "Reasoning"),
            tr(locale, "Reasoning effort for models that support it."), CONTROL_WIDTH,
            setting_dropdown(format!("{id}-reasoning"), thinking,
                std::iter::once((String::new(), gpui::SharedString::from(tr(locale, "Default"))))
                    .chain(levels.iter().map(|(value, label)|
                        ((*value).to_owned(), gpui::SharedString::from(tr(locale, label))))),
                ready && built_in && !levels.is_empty(),
                cx.listener(move |view, value: &str, _, cx| {
                    view.change_ai_assist(group, DirectChange::Thinking(value.to_owned()), cx);
                }))).into_any_element());

        if generation {
            rows.push(setting_row(tr(locale, "Timeout"),
                tr(locale, "Maximum time allowed for one AI Assist job."), CONTROL_WIDTH,
                SettingIntegerField::new("ai-assist-timeout", snapshot.timeout_seconds, (10, 600, 10),
                    tr(locale, "seconds"), ready && built_in,
                    owned_listener(cx, move |view, seconds: u64, _, cx| {
                        view.change_ai_assist(group, DirectChange::Timeout(seconds), cx);
                    }))).into_any_element());
        }
        if group == Group::Operation(NativeAiAssistOperation::AgentWorkReport) {
            rows.push(self.render_summary_model_test(cx));
        }
        if let Some(button) = instructions_button {
            rows.push(setting_row(tr(locale, "Instructions"), tr(locale, "Optional prompt guidance."),
                CONTROL_WIDTH, button)
                .when(!saved.instructions.trim().is_empty(), |row| row.child(
                    div().max_h(px(96.0)).overflow_hidden().child(setting_note(saved.instructions.clone()))))
                .into_any_element());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> NativeAiAssistSnapshot {
        serde_json::from_value(serde_json::json!({
            "revision": 3, "initialized": true, "enabled": true, "autoGenerateAgentTitles": true,
            "autoSummarizeAgentReports": false, "agent": "codex",
            "selectedModelByAgent": {"codex": "gpt-a", "claude": "sonnet"},
            "selectedThinkingByModel": {"gpt-a": "high", "sonnet": "low"},
            "timeoutSeconds": 120, "commitAgent": null, "commitModel": null,
            "commitThinkingByModel": {"gpt-a": "medium"}, "commitInstructions": "Be short"
        })).unwrap()
    }

    #[test]
    fn one_changed_control_keeps_the_other_saved_choices() {
        let snapshot = snapshot();
        assert_eq!(direct_edit(Group::Generation, &snapshot, DirectChange::Timeout(60)),
            Some(NativeAiAssistEdit::Generation {
                agent: "codex".into(), model: "gpt-a".into(), thinking: "high".into(), timeout_seconds: 60 }));
        assert_eq!(direct_edit(Group::Generation, &snapshot, DirectChange::Agent(Some("claude".into()))),
            Some(NativeAiAssistEdit::Generation {
                agent: "claude".into(), model: "sonnet".into(), thinking: "low".into(), timeout_seconds: 120 }));
        assert_eq!(direct_edit(Group::Commit, &snapshot, DirectChange::Thinking("max".into())),
            Some(NativeAiAssistEdit::Commit {
                agent: None, model: String::new(), thinking: "max".into(), instructions: "Be short".into() }));
        assert_eq!(direct_edit(Group::Commit, &snapshot, DirectChange::Agent(Some("pi".into()))),
            Some(NativeAiAssistEdit::Commit {
                agent: Some("pi".into()), model: String::new(), thinking: String::new(),
                instructions: "Be short".into() }));
        assert_eq!(direct_edit(Group::Generation, &snapshot, DirectChange::Agent(Some("custom".into()))), None);
    }

    #[test]
    fn reasoning_levels_follow_the_agent() {
        assert_eq!(reasoning_levels("codex", Some("gpt-a")).len(), 5);
        assert_eq!(reasoning_levels("amp", Some("deep")).len(), 3);
        assert!(reasoning_levels("amp", Some("smart")).is_empty());
        assert!(reasoning_levels("codex", None).is_empty());
    }
}
