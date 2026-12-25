//! Revisioned AI Assist settings UI. Uses only the Host-owned projection,
//! and retains drafts on uncertain writes rather than guessing saved state.
use super::*;
use alera_core::native_ai_assist_contract::{
    is_supported_built_in_ai_assist_agent, NativeAiAssistEdit, NativeAiAssistOperation,
    NativeAiAssistSnapshot, NativeSummaryModelTestRequest, NativeSummaryModelTestResult,
    NativeSummaryModelTestStatus, AI_ASSIST_AGENTS,
};
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_ai_assist_settings_smoke.rs"]
pub(crate) mod smoke;
use gpui_kit::component::switch::Switch;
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
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    smoke_bridge: Option<RuntimeCliBridge>,
}

impl AiAssistSettingsUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let model = cx.new(|cx| QuickOpenInput::with_placeholder("Model ID · blank uses default", cx));
        cx.observe(&model, |view, _, cx| { view.sync_ai_assist_reasoning_model(cx); }).detach();
        Self {
            snapshot: None, busy: false, ticket: 0, status: String::new(), draft: None,
            model,
            thinking: cx.new(|cx| QuickOpenInput::with_placeholder("Reasoning level · blank inherits", cx)),
            timeout: cx.new(|cx| QuickOpenInput::with_placeholder("Timeout in seconds", cx)),
            instructions: cx.new(QuickOpenInput::text_action_prompt),
            model_discovery: AiAssistModelDiscovery::default(),
            summary_test_running: None, summary_test_result: None,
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
        state.status = "Loading Runtime Host AI Assist settings…".into();
        let bridge = state.bridge_override();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?.ai_assist_settings()
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.ai_assist_settings;
                if state.ticket != ticket { return; }
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.status = format!("Host revision {}{}", snapshot.revision,
                            if snapshot.initialized { "" } else { " · defaults not yet saved" });
                        state.snapshot = Some(snapshot);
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

    fn apply_ai_assist_edit(&mut self, edit: NativeAiAssistEdit, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy || self.settings_section.as_deref() != Some("aiAssist") { return; }
        let Some(snapshot) = state.snapshot.as_ref() else { return; };
        let revision = snapshot.revision;
        if state.draft.as_ref().is_some_and(|draft| draft.revision != revision) { return; }
        state.busy = true;
        state.ticket = state.ticket.wrapping_add(1);
        let ticket = state.ticket;
        state.status = "Saving AI Assist through Runtime Host…".into();
        let bridge = state.bridge_override();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                bridge.map(Ok).unwrap_or_else(RuntimeCliBridge::discover)?.edit_ai_assist_settings(revision, &edit)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.ai_assist_settings;
                if state.ticket != ticket { return; }
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.status = format!("Saved and read back · Host revision {}", snapshot.revision);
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
        let label=if state.summary_test_running.is_some() {"Testing…"}else{"Test Model"};
        let mut row=div().flex().flex_col().gap_1()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child("Test Summary Model"))
                .child(native_components::graph_review_action("ai-assist-test-summary-model",ready,
                    native_components::compact_action("ai-assist-test-summary-model",label,ready)
                        .on_click(cx.listener(|view,_,_,cx|view.start_summary_model_test(cx))))))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Uses model quota. Sends only a synthetic connectivity prompt, never work reports. Tests saved settings in Runtime Host."));
        if let Some(request)=identity.as_ref() {
            row=row.child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} / {} · {}",request.agent,
                if request.model.is_empty() {"Agent Default"}else{request.model.as_str()},request.thinking.as_deref().unwrap_or("Default reasoning"))));
        }
        if state.summary_test_running.is_some() {
            row=row.child(div().text_xs().text_color(rgb(MUTED)).child("Test in progress; a new test can run after it finishes."));
        }
        if let Some(result)=state.summary_test_result.as_ref().filter(|r|Some(&r.request)==identity.as_ref()) {
            row=row.child(div().text_sm()
                .child(if result.status==NativeSummaryModelTestStatus::Passed {format!("Passed · {:.2}s",result.elapsed_ms as f64/1000.0)}
                    else {format!("Test not passed · {}",result.status.message())}));
        }
        row.into_any_element()
    }

    fn begin_ai_assist_draft(&mut self, group: Group, cx: &mut Context<Self>) {
        let state = &mut self.ai_assist_settings;
        if state.busy || state.draft.is_some() { return; }
        let Some(snapshot) = state.snapshot.as_ref() else { return; };
        if !group.supported(snapshot) { return; }
        let (agent, model, effective_model, instructions) = match group {
            Group::Generation => {
                let model = snapshot.selected_model_by_agent.get(&snapshot.agent).map(String::as_str).unwrap_or("");
                (Some(snapshot.agent.clone()), model, Some(model), "")
            }
            Group::Commit => (snapshot.commit_agent.clone(), snapshot.commit_model.as_deref().unwrap_or(""),
                snapshot.effective_commit_model(), snapshot.commit_instructions.as_str()),
            Group::Operation(operation) => {
                let Some(config) = snapshot.operations.get(&operation) else { return; };
                let fallback = snapshot.operation_uses_fallback(operation);
                (if fallback { Some(snapshot.effective_operation_agent(operation).to_owned()) }
                    else if operation.diff_only() && config.agent.as_deref()==Some("custom") { None }
                    else { config.agent.clone() },
                    if fallback { "" } else { config.model.as_deref().unwrap_or("") },
                    snapshot.effective_operation_model(operation), config.instructions.as_str())
            }
        };
        let thinking = effective_model.and_then(|m| group.thinking_by_model(snapshot,m)).unwrap_or("");
        if !state.model.update(cx, |input,cx| input.set_query(model,cx))
            || !state.thinking.update(cx, |input,cx| input.set_query(thinking,cx))
            || !state.timeout.update(cx, |input,cx| input.set_query(&snapshot.timeout_seconds.to_string(),cx))
            || !state.instructions.update(cx, |input,cx| input.set_query(instructions,cx)) {
            state.status = "Settings exceed the Native form limit; edit in Classic".into();
            cx.notify();
            return;
        }
        state.model_discovery.invalidate();
        state.draft = Some(Draft {
            group, revision: snapshot.revision, agent,
            reasoning_model: ReasoningModelDraft::new(effective_model),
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
                state.status="Finish IME composition before selecting a model".into();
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
                    native_components::compact_action("ai-assist-refresh-models",if discovery.busy() {"Discovering…"} else {"Refresh models"},!discovery.busy()&&!state.busy)
                        .on_click(cx.listener(|view,_,_,cx|view.discover_ai_assist_models(cx)))))
                .child(div().text_xs().text_color(rgb(MUTED)).child("Local CLI · read-only")));
        } else if agent.is_some() {
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("This Agent has no registered model-list command; enter an exact ID or use its default."));
        }
        if !discovery.status().is_empty() {
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(discovery.status().to_owned()));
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
                        native_components::compact_action("ai-assist-model-prev","Previous",discovery.page()>0)
                            .on_click(cx.listener(|view,_,_,cx|{view.ai_assist_settings.model_discovery.turn_page(-1);cx.notify();}))))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} / {}",discovery.page()+1,discovery.pages())))
                    .child(native_components::graph_review_action("ai-assist-model-next",discovery.page()+1<discovery.pages(),
                        native_components::compact_action("ai-assist-model-next","Next",discovery.page()+1<discovery.pages())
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
                state.status = "Finish IME composition before saving".into();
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
            state.status="Select an allowed built-in Agent before saving this operation.".into();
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
                    state.status = "Select a built-in agent; manage custom commands in Classic.".into(); cx.notify(); return;
                };
                let Ok(timeout_seconds) = state.timeout.read(cx).query().trim().parse::<u64>() else {
                    state.status = "Enter a timeout between 10 and 600 seconds".into(); cx.notify(); return;
                };
                if !(10..=600).contains(&timeout_seconds) {
                    state.status = "Enter a timeout between 10 and 600 seconds".into(); cx.notify(); return;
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
        let generation = group == Group::Generation;
        let ready = !state.busy && state.draft.is_none();
        let id = group.id();
        let supported = state.snapshot.as_ref().is_some_and(|s| group.supported(s));
        let mut panel = div().id(id).p_3().rounded_lg().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child(title.to_owned()))
                .child(native_components::graph_review_action(
                    group.refresh_id(), ready,
                    native_components::compact_action(format!("{id}-refresh"),"Refresh",ready)
                        .on_click(cx.listener(|view,_,_,cx| view.refresh_ai_assist_settings(cx)))))
                .child(native_components::graph_review_action(
                    group.edit_id(), ready && supported,
                    native_components::compact_action(format!("{id}-edit"),"Configure",ready && supported)
                        .on_click(cx.listener(move |view,_,_,cx| view.begin_ai_assist_draft(group,cx))))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone()));
        if let Some(snapshot) = state.snapshot.as_ref() {
            if generation {
                panel = panel.child(Switch::new("ai-assist-enabled").label("Enable AI Assist")
                    .checked(snapshot.enabled).disabled(!ready)
                    .on_change(cx.listener(|view,next,_,cx| { if view.ai_assist_settings.draft.is_none() {
                        view.apply_ai_assist_edit(NativeAiAssistEdit::SetEnabled{enabled:*next},cx);
                    }})))
                    .child(Switch::new("ai-assist-auto-titles").label("Auto-Generate Agent Titles")
                    .checked(snapshot.auto_generate_agent_titles).disabled(!ready)
                    .on_change(cx.listener(|view,next,_,cx| { if view.ai_assist_settings.draft.is_none() {
                        view.apply_ai_assist_edit(NativeAiAssistEdit::SetAutoTitles{enabled:*next},cx);
                    }})))
                    .child(div().text_sm().child(format!("Agent: {} · Model: {} · Timeout: {}s",
                        snapshot.agent, snapshot.selected_model_by_agent.get(&snapshot.agent).map(String::as_str).unwrap_or("Provider default"),
                        snapshot.timeout_seconds)));
                if snapshot.agent == "custom" {
                    panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child("Existing custom command is preserved and managed only in Classic."));
                }
            } else if let Group::Operation(operation) = group {
                if operation==NativeAiAssistOperation::AgentWorkReport {
                    panel=panel.child(Switch::new("ai-assist-auto-reports").label("Auto-Summarize Agent Work Reports")
                        .checked(snapshot.auto_summarize_agent_reports).disabled(!ready)
                        .on_change(cx.listener(|view,next,_,cx| { if view.ai_assist_settings.draft.is_none() {
                            view.apply_ai_assist_edit(NativeAiAssistEdit::SetAutoReports{enabled:*next},cx);
                        }})))
                        .child(div().text_xs().text_color(rgb(MUTED)).child("Opt-in: sends completed model replies to the configured Codex, Claude, Pi or Vibe provider. Disabling preserves existing summaries and original replies."));
                }
                if let Some(config) = snapshot.operations.get(&operation) {
                    let agent = snapshot.effective_operation_agent(operation);
                    let model = snapshot.effective_operation_model(operation);
                    let thinking = model.and_then(|m| config.thinking_by_model.get(m)
                        .or_else(|| snapshot.selected_thinking_by_model.get(m))).map(String::as_str).unwrap_or("Provider default");
                    panel = panel.child(div().text_sm().child(format!("Effective agent: {agent} · Model: {} · Reasoning: {thinking}", model.unwrap_or("Provider default"))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(if config.instructions.is_empty() {"Default instructions"} else {"Custom instructions configured"}));
                    if operation.diff_only() {
                        panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(
                            if snapshot.operation_uses_fallback(operation) {
                                "Classic falls back to Codex for diff-only access. Configure an allowed agent to save an explicit override."
                            } else { "Classic diff-only agent policy: Codex, Claude, Copilot, Pi, Grok or Vibe." }));
                    }
                    match operation {
                        NativeAiAssistOperation::AgentTitle => {
                            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(if !snapshot.enabled || !snapshot.auto_generate_agent_titles {
                                "Automatic titles are off. Enable AI Assist and Auto-Generate Agent Titles in Generation to activate them."
                            } else { "Automatic titles use the saved Agent Titles configuration." }));
                        }
                        NativeAiAssistOperation::AgentWorkReport => {
                            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(
                                if !snapshot.operation_agent_available(operation) {
                                    "Reports unavailable: choose Codex, Claude, Pi or Vibe. No fallback provider will receive reports."
                                } else if !snapshot.enabled {
                                    "AI Assist is disabled. Report settings are saved, but no generation runs."
                                } else if snapshot.auto_summarize_agent_reports {
                                    "Automatic work-report summaries enabled."
                                } else { "Automatic summaries are off; saved model preferences are retained." }));
                        }
                        NativeAiAssistOperation::SpeechMessage => {
                            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(
                                if !snapshot.operation_agent_available(operation) {
                                    "Speech processing requires a built-in Agent; custom commands are not supported."
                                } else { "Configure text cleanup/rewrite after transcription, not the speech-to-text engine." }));
                        }
                        _ => {}
                    }
                    if operation==NativeAiAssistOperation::AgentWorkReport {
                        panel=panel.child(self.render_summary_model_test(cx));
                    }
                    panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child("Shared Classic setting; Native generation entry points may differ."));
                } else {
                    panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child("This CLI does not expose the operation. Update the compatible Runtime CLI."));
                }
            } else {
                let agent = snapshot.effective_commit_agent();
                let model = snapshot.effective_commit_model();
                let thinking = model.and_then(|m| snapshot.commit_thinking_by_model.get(m)
                    .or_else(|| snapshot.selected_thinking_by_model.get(m))).map(String::as_str).unwrap_or("Provider default");
                panel = panel.child(div().text_sm().child(format!("Effective agent: {agent} · Model: {} · Reasoning: {thinking}", model.unwrap_or("Provider default"))))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(if is_supported_built_in_ai_assist_agent(agent) {
                        "Native AI Commit uses the staged-only read-only agent adapter."
                    } else { "Native AI Commit supports built-in agents; select an override here." }))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(if snapshot.commit_instructions.is_empty() {
                        "Default commit instructions"
                    } else { "Custom commit instructions configured" }));
            }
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
                        option.unwrap_or("Inherit"), selected, supported)
                        .on_click(cx.listener(move |view,_,window,cx| view.choose_ai_assist_draft_agent(value.clone(),window,cx)))));
            }
            let form = div().p_2().rounded_md().border_1().border_color(rgb(BORDER)).flex().flex_col().gap_2()
                .child(div().text_sm().child("Agent")).child(agents)
                .when(state.snapshot.is_some() && !valid_selection,|form|form.child(div().text_xs().text_color(rgb(MUTED))
                    .child("Choose a supported Agent to replace the legacy setting before saving.")))
                .child(div().text_xs().text_color(rgb(MUTED)).child(if generation {"Model ID (blank = provider default)"} else {"Model override (blank = inherit)"}))
                .child(state.model.clone())
                .child(self.render_ai_assist_model_discovery(cx))
                .child(div().text_xs().text_color(rgb(MUTED)).child(if generation {"Reasoning for selected model; blank removes preference"} else if group == Group::Commit {"Reasoning override: low / medium / high / xhigh / max; blank inherits"} else if group==Group::Operation(NativeAiAssistOperation::AgentWorkReport) {"Report reasoning: off / on / none / minimal / low / medium / high / xhigh / max / default; blank inherits"} else {"Provider-specific reasoning level; blank inherits"}))
                .child(state.thinking.clone());
            panel = panel.child(form.when(generation,|form| form.child(div().text_xs().child("Timeout (10–600 seconds)")).child(state.timeout.clone()))
                .when(!generation,|form| form.child(div().text_xs().child("Instructions (blank = default)")).child(state.instructions.clone()))
                .child(div().flex().gap_2()
                    .child(native_components::graph_review_action("ai-assist-save",valid_selection,
                        native_components::compact_action("ai-assist-save","Save",valid_selection)
                            .on_click(cx.listener(|view,_,window,cx| view.save_ai_assist_draft(window,cx)))))
                    .child(native_components::graph_review_action("ai-assist-cancel",true,
                        native_components::compact_action("ai-assist-cancel","Cancel",true)
                            .on_click(cx.listener(|view,_,_,cx| view.cancel_ai_assist_draft(cx)))))));
        }
        panel.into_any_element()
    }
}
