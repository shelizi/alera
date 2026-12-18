//! Real painted Settings actions, bounded fixture inputs, and actual
//! authenticated Runtime Host roundtrips. No agent execution or real Host.
use super::*;
use crate::native_semantic_navigation_ui::smoke::click_settings_action;

pub(crate) const STEPS: usize = 68;

fn require(ok: bool, message: impl Into<String>) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message.into()) }
}

fn show_group(entity: &Entity<Workbench>, title: &str, cx: &mut App) {
    entity.update(cx, |view,cx| {
        assert!(view.runtime_bridge.is_none() && !view.settings_shared_busy);
        view.settings_shared_busy = true;
        view.show_native_settings_section("aiAssist",cx).unwrap();
        view.settings_menu_search.update(cx, |input,cx| input.set_query(title,cx));
        view.show_native_settings_section("aiAssist",cx).unwrap();
        view.settings_shared_busy = false;
        cx.notify();
    });
}

fn fill(input: &Entity<QuickOpenInput>, value: &str, window: &mut Window, cx: &mut App) -> Result<bool,String> {
    if input.read(cx).query() != value {
        require(input.update(cx, |input,cx| input.set_query(value,cx)), "fixture input could not be set")?;
        return Ok(false);
    }
    Ok(input.update(cx, |input,cx| input.form_action_ready(window,cx)))
}

fn ready_snapshot(view: &Workbench) -> Result<Option<&NativeAiAssistSnapshot>,String> {
    if view.ai_assist_settings.busy { return Ok(None); }
    view.ai_assist_settings.snapshot.as_ref().map(Some)
        .ok_or_else(|| format!("Host settings unavailable: {}",view.ai_assist_settings.status))
}

pub(crate) fn advance(
    step: usize, bridge: &RuntimeCliBridge, fixture_runtime: &std::path::Path, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App
) -> Result<bool,String> {
    let view = entity.read(cx);
    let state = &view.ai_assist_settings;
    match step {
        0 => {
            require(view.runtime_bridge.is_none() && view.session_store.is_none() && view.native_settings_store.is_none(),
                "AI Assist smoke is not isolated")?;
            entity.update(cx, |view,cx| { view.ai_assist_settings.smoke_bridge = Some(bridge.clone()); cx.notify(); });
            show_group(entity,"Generation",cx);
        }
        1 => {
            let Some(snapshot) = ready_snapshot(view)? else { return Ok(false); };
            require(snapshot.initialized && !snapshot.enabled && snapshot.agent == "cursor" && snapshot.operations.len()==7,
                "unexpected fixture settings")?;
            if !click_settings_action("ai-assist-edit-generation",entity,window,cx) {return Ok(false);}
        }
        2 => {
            require(state.draft.as_ref().is_some_and(|d|d.group == Group::Generation),"Generation configure failed")?;
            if !click_settings_action("ai-assist-agent-codex",entity,window,cx) {return Ok(false);}
        }
        3 => {
            require(state.draft.as_ref().is_some_and(|d|d.agent.as_deref()==Some("codex")),"actual Codex choice failed")?;
            let fields = [(state.model.clone(),"fixture-code"),(state.thinking.clone(),"medium"),(state.timeout.clone(),"160")];
            for (input,value) in fields { if !fill(&input,value,window,cx)? { return Ok(false); } }
            if !click_settings_action("ai-assist-save",entity,window,cx) {return Ok(false);}
        }
        4 => {
            let Some(snapshot)=ready_snapshot(view)? else {return Ok(false);};
            require(state.draft.is_none() && snapshot.agent=="codex" && snapshot.timeout_seconds==160
                && snapshot.selected_model_by_agent.get("codex").map(String::as_str)==Some("fixture-code")
                && snapshot.selected_thinking_by_model.get("fixture-code").map(String::as_str)==Some("medium")
                && !snapshot.enabled && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*snapshot,
                "Generation actual UI save/readback failed")?;
            println!("AI_ASSIST_GUI_PASS Generation real Configure, Provider, Save and Host readback");
            show_group(entity,"Commit Messages",cx);
        }
        5 => {
            if ready_snapshot(view)?.is_none(){return Ok(false);}
            if !click_settings_action("ai-assist-edit-commit",entity,window,cx){return Ok(false);}
        }
        6 => {
            require(state.draft.as_ref().is_some_and(|d|d.group==Group::Commit),"Commit configure failed")?;
            if !click_settings_action("ai-assist-agent-claude",entity,window,cx){return Ok(false);}
        }
        7 => {
            require(state.draft.as_ref().is_some_and(|d|d.agent.as_deref()==Some("claude")),"Claude choice failed")?;
            let fields=[(state.model.clone(),"fixture-claude"),(state.thinking.clone(),"high"),(state.instructions.clone(),"Synthetic 中文 commit instructions")];
            for (input,value) in fields {if !fill(&input,value,window,cx)?{return Ok(false);}}
            if !click_settings_action("ai-assist-save",entity,window,cx){return Ok(false);}
        }
        8 => {
            let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
            require(state.draft.is_none() && snapshot.commit_agent.as_deref()==Some("claude")
                && snapshot.commit_model.as_deref()==Some("fixture-claude") && snapshot.commit_instructions=="Synthetic 中文 commit instructions"
                && snapshot.commit_thinking_by_model.get("fixture-claude").map(String::as_str)==Some("high")
                && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*snapshot,"Commit actual UI save/readback failed")?;
            println!("AI_ASSIST_GUI_PASS Commit settings real independent model/reasoning/prompt readback");
            show_group(entity,NativeAiAssistOperation::ALL[0].title(),cx);
        }
        9..=36 => {
            let target=NativeAiAssistOperation::ALL[(step-9)/4];
            let group=Group::Operation(target);
            let stage=(step-9)%4;
            let inherit=target==NativeAiAssistOperation::WorkspaceIdentity;
            let expected_agent=match target {
                NativeAiAssistOperation::WorkspaceIdentity => None,
                NativeAiAssistOperation::AgentTitle => Some("claude"),
                NativeAiAssistOperation::SpeechMessage => Some("cursor"),
                _ => Some("pi"),
            };
            let expected_model=if inherit{String::new()}else{format!("fixture/{}",target.key())};
            let instructions=format!("Synthetic {} prompt 中文",target.key());
            match stage {
                0 => {
                    let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
                    if target==NativeAiAssistOperation::ReadingDiff {
                        require(snapshot.operation_uses_fallback(target) && snapshot.effective_operation_agent(target)=="codex"
                            && snapshot.effective_operation_model(target)==Some("fixture-code"),"Classic diff fallback did not use Codex model")?;
                    }
                    if target==NativeAiAssistOperation::AgentTitle {
                        require(snapshot.operations[&target].instructions=="fixture-title"
                            && snapshot.operations[&target].thinking_by_model.get("title-model").map(String::as_str)==Some("medium"),
                            "prior title settings lost before operation edit")?;
                    }
                    if matches!(target,NativeAiAssistOperation::AgentWorkReport|NativeAiAssistOperation::SpeechMessage) {
                        require(!snapshot.operation_agent_available(target) && !snapshot.operation_uses_fallback(target),
                            "legacy unsupported report/speech provider incorrectly represented as available or redirected")?;
                    }
                    if !click_settings_action(group.edit_id(),entity,window,cx){return Ok(false);}
                }
                1 => {
                    require(state.draft.as_ref().is_some_and(|d|d.group==group),"operation configure failed")?;
                    if target.diff_only() {
                        require(native_components::review_action("ai-assist-agent-cursor").is_none()
                            && native_components::review_action("ai-assist-agent-agy").is_none(),"unsafe diff-only provider was rendered")?;
                    }
                    if target==NativeAiAssistOperation::AgentWorkReport {
                        for forbidden in ["cursor","copilot","agy","grok","amp","opencode","opencode2","fx"] {
                            require(native_components::review_action(&format!("ai-assist-agent-{forbidden}")).is_none(),
                                format!("report adapter must not offer {forbidden}"))?;
                        }
                    }
                    let probe=match expected_agent {
                        None=>"ai-assist-agent-inherit",
                        Some("claude")=>"ai-assist-agent-claude",
                        Some("cursor")=>"ai-assist-agent-cursor",
                        _=>"ai-assist-agent-pi",
                    };
                    if !click_settings_action(probe,entity,window,cx){return Ok(false);}
                }
                2 => {
                    require(state.draft.as_ref().is_some_and(|d|d.agent.as_deref()==expected_agent),"operation provider choice failed")?;
                    let fields=[(state.model.clone(),expected_model.as_str()),(state.thinking.clone(),"low"),(state.instructions.clone(),instructions.as_str())];
                    for (input,value) in fields {if !fill(&input,value,window,cx)?{return Ok(false);}}
                    if !click_settings_action("ai-assist-save",entity,window,cx){return Ok(false);}
                }
                _ => {
                    let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
                    let config=snapshot.operations.get(&target).ok_or("operation missing after save")?;
                    let model=if inherit{"fixture-code"}else{expected_model.as_str()};
                    require(state.draft.is_none() && config.agent.as_deref()==expected_agent
                        && config.model.as_deref()==(!inherit).then_some(model)
                        && config.thinking_by_model.get(model).map(String::as_str)==Some("low")
                        && config.instructions==instructions
                        && snapshot.effective_operation_model(target)==Some(model)
                        && snapshot.commit_instructions=="Synthetic 中文 commit instructions"
                        && !snapshot.enabled && !snapshot.auto_generate_agent_titles && !snapshot.auto_summarize_agent_reports
                        && snapshot.operation_agent_available(target)
                        && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*snapshot,
                        format!("{} operation save/readback failed",target.key()))?;
                    println!("AI_ASSIST_GUI_PASS {} actual provider/model/reasoning/prompt saved independently",target.key());
                    let next=(step-9)/4+1;
                    show_group(entity,NativeAiAssistOperation::ALL.get(next).map(|t|t.title()).unwrap_or("Commit Messages"),cx);
                }
            }
        }
        37 => {
            if ready_snapshot(view)?.is_none(){return Ok(false);}
            if !click_settings_action("ai-assist-edit-commit",entity,window,cx){return Ok(false);}
        }
        38 => {
            require(state.draft.as_ref().is_some_and(|d|d.group==Group::Commit),"conflict draft missing")?;
            let input=state.instructions.clone();
            let revision=state.snapshot.as_ref().ok_or("conflict snapshot absent")?.revision;
            if !fill(&input,"STALE draft must remain",window,cx)? {return Ok(false);}
            // A separate actual CLI client writes while the reviewed Native
            // form is still open. No fake UI revision or fake readback.
            bridge.edit_ai_assist_settings(revision,&NativeAiAssistEdit::SetAutoTitles{enabled:true})
                .map_err(|e|e.to_string())?;
        }
        39 => {
            if !click_settings_action("ai-assist-save",entity,window,cx){return Ok(false);}
        }
        40 => {
            if state.busy{return Ok(false);}
            require(state.snapshot.is_none() && state.draft.is_some()
                && state.instructions.read(cx).query()=="STALE draft must remain"
                && state.status.contains("Save not confirmed"),"stale Host revision was overwritten or draft discarded")?;
            let saved=bridge.ai_assist_settings().map_err(|e|e.to_string())?;
            require(saved.commit_instructions=="Synthetic 中文 commit instructions" && saved.auto_generate_agent_titles,
                "conflict changed real Host data")?;
            println!("AI_ASSIST_GUI_PASS concurrent Host edit rejects stale UI save and keeps local draft");
            if !click_settings_action("ai-assist-cancel",entity,window,cx){return Ok(false);}
        }
        41 => {
            require(state.draft.is_none(),"Cancel did not retire stale draft")?;
            if !click_settings_action("ai-assist-commit-refresh",entity,window,cx){return Ok(false);}
        }
        42 => {
            let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
            require(snapshot.auto_generate_agent_titles && snapshot.commit_instructions=="Synthetic 中文 commit instructions"
                && !snapshot.enabled && !snapshot.auto_summarize_agent_reports
                && snapshot.operations.len()==7 && snapshot.selected_model_by_agent.get("cursor").map(String::as_str)==Some("fixture-cursor"),
                "refresh lost Host preferences")?;
            for target in NativeAiAssistOperation::ALL {
                require(snapshot.operations[&target].instructions==format!("Synthetic {} prompt 中文",target.key()),
                    format!("{} changed after editing another operation",target.key()))?;
            }
            println!("AI_ASSIST_GUI_PASS refresh after conflict returns authoritative settings for all nine groups");
            let root=view.model.root().to_path_buf();
            #[cfg(windows)]
            let script=root.join("fixture-model-cli.cmd");
            #[cfg(not(windows))]
            let script=root.join("fixture-model-cli");
            #[cfg(windows)]
            let source=concat!(
                "@echo off\r\n",
                "if not \"%~1\"==\"debug\" exit /b 5\r\n",
                "if not \"%~2\"==\"models\" exit /b 5\r\n",
                "if not \"%~3\"==\"\" exit /b 5\r\n",
                "echo debug models>>\"%~dp0fixture-model-discovery.log\"\r\n",
                "echo {\"models\":[{\"slug\":\"fixture-detected-first\"},{\"slug\":\"fixture-detected-second\"}]}\r\n"
            );
            #[cfg(not(windows))]
            let source=concat!(
                "#!/bin/sh\n",
                "[ \"$1\" = debug ] && [ \"$2\" = models ] && [ \"$#\" = 2 ] || exit 5\n",
                "printf 'debug models\\n' >> \"$(dirname \"$0\")/fixture-model-discovery.log\"\n",
                "printf '%s\\n' '{\"models\":[{\"slug\":\"fixture-detected-first\"},{\"slug\":\"fixture-detected-second\"}]}'\n"
            );
            std::fs::write(&script,source).map_err(|e|e.to_string())?;
            #[cfg(unix)] {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&script,std::fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;
            }
            entity.update(cx,|view,cx| {
                view.native_settings.agent_executable_paths.insert("codex".into(),script.to_string_lossy().into_owned());
                cx.notify();
            });
            show_group(entity,"Generation",cx);
        }
        43 => {
            if ready_snapshot(view)?.is_none(){return Ok(false);}
            require(!view.model.root().join("fixture-model-discovery.log").exists(),"opening settings ran model discovery")?;
            if !click_settings_action("ai-assist-edit-generation",entity,window,cx){return Ok(false);}
        }
        44 => {
            require(state.draft.as_ref().is_some_and(|d|d.group==Group::Generation),"model discovery draft missing")?;
            require(!view.model.root().join("fixture-model-discovery.log").exists(),"opening draft ran model discovery")?;
            if !click_settings_action("ai-assist-refresh-models",entity,window,cx){return Ok(false);}
        }
        45 => {
            if state.model_discovery.busy(){return Ok(false);}
            require(state.model_discovery.visible()==["fixture-detected-first","fixture-detected-second"],
                format!("actual model-list discovery failed: {}",state.model_discovery.status()))?;
            require(state.model.read(cx).query()=="fixture-code"
                && state.thinking.read(cx).query()=="medium"
                && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*state.snapshot.as_ref().ok_or("Host snapshot missing")?,
                "discovery changed the draft or Host without selection/save")?;
            let log=std::fs::read_to_string(view.model.root().join("fixture-model-discovery.log")).map_err(|e|e.to_string())?;
            require(log.lines().collect::<Vec<_>>()==["debug models"],"discovery invoked unexpected CLI arguments")?;
            if !click_settings_action("ai-assist-detected-second",entity,window,cx){return Ok(false);}
        }
        46 => {
            require(state.model.read(cx).query()=="fixture-detected-second" && state.thinking.read(cx).query().is_empty(),
                "detected model did not populate draft or retained unrelated model reasoning")?;
            require(bridge.ai_assist_settings().map_err(|e|e.to_string())?==*state.snapshot.as_ref().ok_or("Host snapshot missing")?,
                "selecting discovered model wrote Host before Save")?;
            if !click_settings_action("ai-assist-save",entity,window,cx){return Ok(false);}
        }
        47 => {
            let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
            require(state.draft.is_none() && state.model_discovery.visible().is_empty()
                && snapshot.selected_model_by_agent.get("codex").map(String::as_str)==Some("fixture-detected-second")
                && snapshot.selected_thinking_by_model.get("fixture-code").map(String::as_str)==Some("medium")
                && snapshot.timeout_seconds==160 && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*snapshot,
                "selected model Save/readback did not preserve prior model reasoning")?;
            println!("AI_ASSIST_GUI_PASS explicit fixed CLI model list, actual detected-model choice, no premature Host write, correct model-specific reasoning");
            if !click_settings_action("ai-assist-edit-generation",entity,window,cx){return Ok(false);}
        }
        48 => {
            require(state.draft.is_some(),"second model discovery draft missing")?;
            if !click_settings_action("ai-assist-refresh-models",entity,window,cx){return Ok(false);}
        }
        49 => {
            if !click_settings_action("ai-assist-agent-claude",entity,window,cx){return Ok(false);}
        }
        50 => {
            require(state.draft.as_ref().is_some_and(|d|d.agent.as_deref()==Some("claude")),"provider switch during discovery failed")?;
            if state.model_discovery.busy(){return Ok(false);}
            require(state.model_discovery.visible().is_empty()
                && native_components::review_action("ai-assist-detected-first").is_none()
                && native_components::review_action("ai-assist-refresh-models").is_none(),
                "previous provider model choices leaked into new provider")?;
            if !click_settings_action("ai-assist-cancel",entity,window,cx){return Ok(false);}
        }
        51 => {
            require(state.draft.is_none() && state.model_discovery.visible().is_empty()
                && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*state.snapshot.as_ref().ok_or("Host snapshot missing")?,
                "cancel after provider switch altered saved Host settings")?;
            println!("AI_ASSIST_GUI_PASS switching provider retires previous model results; cancel leaves Host unchanged");
            show_group(entity,"Agent Work Reports",cx);
        }
        52 => {
            let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
            let Some((_,enabled))=native_components::review_action("ai-assist-test-summary-model") else{return Ok(false);};
            let log=fixture_runtime.join("summary-fixture-bin").join("invocations.log");
            require(!enabled && !snapshot.enabled && !log.exists(),"disabled summary model diagnostic invoked provider")?;
            let saved=bridge.edit_ai_assist_settings(snapshot.revision,&NativeAiAssistEdit::SetAutoTitles{enabled:false}).map_err(|e|e.to_string())?;
            bridge.edit_ai_assist_settings(saved.revision,&NativeAiAssistEdit::SetEnabled{enabled:true}).map_err(|e|e.to_string())?;
            if !click_settings_action("ai-assist-report-refresh",entity,window,cx){return Err("report refresh not available".into());}
        }
        53 => {
            let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
            require(snapshot.enabled && !snapshot.auto_summarize_agent_reports && !snapshot.auto_generate_agent_titles
                && snapshot.summary_model_test_request().as_ref().is_some_and(|r|r.agent=="pi" && r.model=="fixture/agentWorkReport" && r.thinking.as_deref()==Some("low")),
                "saved summary test identity differs from reviewed settings")?;
            if !click_settings_action("ai-assist-test-summary-model",entity,window,cx){return Ok(false);}
        }
        54 => {
            if state.summary_test_running.is_some(){return Ok(false);}
            let result=state.summary_test_result.as_ref().ok_or("summary test has no result")?;
            require(result.status==NativeSummaryModelTestStatus::Passed,format!("actual summary test failed: {:?}",result.status))?;
            let log=fixture_runtime.join("summary-fixture-bin").join("invocations.log");
            require(std::fs::read_to_string(log).map_err(|e|e.to_string())?.lines().count()==1
                && bridge.ai_assist_settings().map_err(|e|e.to_string())?==*state.snapshot.as_ref().ok_or("missing summary snapshot")?,
                "model test repeated or mutated saved settings")?;
            println!("AI_ASSIST_GUI_PASS actual Test Summary Model fixed Pi fixture, saved identity, no settings write");
            if !click_settings_action("ai-assist-edit-report",entity,window,cx){return Ok(false);}
        }
        55 => {
            require(state.draft.as_ref().is_some_and(|d|d.group==Group::Operation(NativeAiAssistOperation::AgentWorkReport))
                && native_components::review_action("ai-assist-test-summary-model").is_some_and(|(_,enabled)|!enabled),
                "summary model test must be disabled while editing")?;
            if !click_settings_action("ai-assist-cancel",entity,window,cx){return Ok(false);}
        }
        56 => {
            require(state.draft.is_none(),"report draft not cancelled")?;
            let fail=fixture_runtime.join("summary-fixture-bin").join("invocations.log.fail");
            std::fs::write(fail,"").map_err(|e|e.to_string())?;
            if !click_settings_action("ai-assist-test-summary-model",entity,window,cx){return Ok(false);}
        }
        57 => {
            if state.summary_test_running.is_some(){return Ok(false);}
            let result=state.summary_test_result.as_ref().ok_or("failure test has no result")?;
            require(result.status==NativeSummaryModelTestStatus::UnexpectedResponse,
                format!("incorrect synthetic marker counted as success: {:?}",result.status))?;
            let log=fixture_runtime.join("summary-fixture-bin").join("invocations.log");
            require(std::fs::read_to_string(log).map_err(|e|e.to_string())?.lines().count()==2,
                "unexpected provider call count")?;
            let revision=state.snapshot.as_ref().ok_or("missing summary snapshot")?.revision;
            bridge.edit_ai_assist_settings(revision,&NativeAiAssistEdit::SetEnabled{enabled:false}).map_err(|e|e.to_string())?;
            if !click_settings_action("ai-assist-test-summary-model",entity,window,cx){return Err("stale diagnostic hit target missing".into());}
        }
        58 => {
            if state.summary_test_running.is_some(){return Ok(false);}
            let result=state.summary_test_result.as_ref().ok_or("stale diagnostic has no result")?;
            require(result.status==NativeSummaryModelTestStatus::SettingsChanged,
                format!("stale diagnostic was not refused: {:?}",result.status))?;
            let log=fixture_runtime.join("summary-fixture-bin").join("invocations.log");
            require(std::fs::read_to_string(log).map_err(|e|e.to_string())?.lines().count()==2,
                "stale diagnostic invoked the provider")?;
            println!("AI_ASSIST_GUI_PASS wrong marker and stale revision correctly refused; no extra provider call");
            if !click_settings_action("ai-assist-report-refresh",entity,window,cx){return Ok(false);}
        }
        59 => {
            let Some(snapshot)=ready_snapshot(view)? else{return Ok(false);};
            require(!snapshot.enabled && snapshot.summary_model_test_request().is_none()
                && native_components::review_action("ai-assist-test-summary-model").is_some_and(|(_,enabled)|!enabled),
                "refresh left stale summary test enabled")?;
            // Leave the isolation fixture in its original disabled state.
            entity.update(cx,|view,cx| {view.dismiss_native_settings(window,cx);cx.notify();});
        }
        60 => {
            require(view.settings_section.is_none() && view.runtime_bridge.is_none() && view.session_store.is_none(),
                "AI Assist smoke escaped isolated Host or dialog failed to close")?;
        }
        61 => {
            require(!bridge.ai_assist_settings().map_err(|e|e.to_string())?.enabled,"fixture master switch was not restored")?;
        }
        62 => show_group(entity, "Generation", cx),
        63 => {
            if ready_snapshot(view)?.is_none() { return Ok(false); }
            if !click_settings_action("ai-assist-edit-generation", entity, window, cx) { return Ok(false); }
        }
        64 => {
            let thinking = state.thinking.clone();
            let model = state.model.clone();
            require(thinking.update(cx, |input, cx| input.set_query("high", cx)),
                "could not edit the current model's draft reasoning")?;
            require(model.update(cx, |input, cx| input.set_query("fixture/typed", cx)),
                "could not replace the model ID directly")?;
        }
        65 => {
            require(state.thinking.read(cx).query().is_empty(), "direct model edit copied old reasoning")?;
            let model = state.model.clone();
            require(model.update(cx, |input, cx| input.set_query("fixture-code", cx)),
                "could not restore the recognized model ID")?;
        }
        66 => {
            require(state.thinking.read(cx).query() == "medium",
                "direct typing did not restore the earlier model's reasoning")?;
            if !click_settings_action("ai-assist-cancel", entity, window, cx) { return Ok(false); }
        }
        67 => {
            let snapshot = bridge.ai_assist_settings().map_err(|e| e.to_string())?;
            require(state.draft.is_none() && snapshot.selected_model_by_agent.get("codex").map(String::as_str)
                == Some("fixture-detected-second")
                && snapshot.selected_thinking_by_model.get("fixture-code").map(String::as_str) == Some("medium")
                && !snapshot.selected_thinking_by_model.contains_key("fixture/typed"),
                "unsubmitted typing modified Host settings")?;
            entity.update(cx, |view, cx| view.dismiss_native_settings(window, cx));
            println!("AI_ASSIST_GUI_PASS direct model edits replace only draft reasoning; cancel leaves Host unchanged");
        }
        _ => return Err("unexpected AI Assist GUI step".into()),
    }
    Ok(true)
}

pub(crate) fn diagnostic(view: &Workbench) -> String {
    let state=&view.ai_assist_settings;
    format!("busy={} snapshot={} draft={} summary_test={} status={}",state.busy,state.snapshot.is_some(),state.draft.is_some(),state.summary_test_running.is_some(),state.status)
}
