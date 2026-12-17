//! Narrow, revisioned Native AI Assist projection and edits. This is a
//! settings contract, not an execution API. Never expose custom commands or
//! unrelated operation instructions in the Native projection.
use super::{validate_ai_assist_settings, RuntimeAiAssistPromptSettings, RuntimeAiAssistSettings, AI_ASSIST_AGENTS};
use anyhow::{bail, Result};
pub use crate::native_ai_assist_contract::{NativeAiAssistEdit, NativeAiAssistSnapshot};
use crate::native_ai_assist_contract::{
    is_supported_built_in_ai_assist_agent, NativeAiAssistOperation, NativeAiAssistOperationSettings,
};
use std::collections::HashMap;

const COMMIT: &str = "commitMessage";

impl NativeAiAssistSnapshot {
    pub fn from_settings(revision: i64, initialized: bool, settings: &RuntimeAiAssistSettings) -> Self {
        let prompt = settings.prompt_settings_by_operation.get(COMMIT);
        Self {
            revision, initialized, enabled: settings.enabled,
            auto_generate_agent_titles: settings.auto_generate_agent_titles,
            auto_summarize_agent_reports: settings.auto_summarize_agent_reports,
            agent: settings.agent.clone(),
            selected_model_by_agent: settings.selected_model_by_agent.clone(),
            selected_thinking_by_model: settings.selected_thinking_by_model.clone(),
            timeout_seconds: settings.timeout_seconds,
            commit_agent: prompt.and_then(|p| p.agent.clone()),
            commit_model: prompt.and_then(|p| p.model.clone()),
            commit_thinking_by_model: settings.selected_thinking_by_operation.get(COMMIT).cloned().unwrap_or_default(),
            commit_instructions: settings.instructions_by_operation.get(COMMIT).cloned().unwrap_or_default(),
            operations: NativeAiAssistOperation::ALL.into_iter().map(|operation| {
                let key = operation.key();
                let prompt = settings.prompt_settings_by_operation.get(key);
                (operation, NativeAiAssistOperationSettings {
                    agent: prompt.and_then(|p| p.agent.clone()),
                    model: prompt.and_then(|p| p.model.clone()),
                    thinking_by_model: settings.selected_thinking_by_operation.get(key).cloned().unwrap_or_default(),
                    instructions: settings.instructions_by_operation.get(key).cloned().unwrap_or_default(),
                })
            }).collect(),
        }
    }

}

fn checked_model(raw: String) -> Result<Option<String>> {
    let raw = raw.trim();
    if raw.len() > 128 || raw.starts_with('-') || !raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'|b'/'|b':'|b'+'|b'@')) {
        bail!("Invalid AI Assist model");
    }
    Ok((!raw.is_empty()).then(|| raw.to_owned()))
}

fn checked_thinking(raw: String) -> Result<Option<String>> {
    let raw = raw.trim();
    if raw.len() > 32 || !raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') || raw.starts_with('-') {
        bail!("Invalid AI Assist reasoning level");
    }
    Ok((!raw.is_empty()).then(|| raw.to_owned()))
}

fn set_optional(map: &mut HashMap<String, String>, key: String, value: Option<String>) {
    if let Some(value) = value {
        map.insert(key, value);
    } else {
        map.remove(&key);
    }
}

/// Modify only the explicitly selected settings. A new custom command or
/// custom agent selection is never admitted by Native.
pub fn apply_native_ai_assist_edit(mut settings: RuntimeAiAssistSettings, edit: NativeAiAssistEdit) -> Result<RuntimeAiAssistSettings> {
    match edit {
        NativeAiAssistEdit::SetEnabled { enabled } => settings.enabled = enabled,
        NativeAiAssistEdit::SetAutoTitles { enabled } => settings.auto_generate_agent_titles = enabled,
        NativeAiAssistEdit::SetAutoReports { enabled } => settings.auto_summarize_agent_reports = enabled,
        NativeAiAssistEdit::Generation { agent, model, thinking, timeout_seconds } => {
            if !AI_ASSIST_AGENTS.contains(&agent.as_str()) || agent == "custom" {
                bail!("Select a supported built-in agent; custom commands are managed in Classic");
            }
            if !(10..=600).contains(&timeout_seconds) {
                bail!("AI Assist timeout must be between 10 and 600 seconds");
            }
            let model = checked_model(model)?;
            let thinking = checked_thinking(thinking)?;
            if model.is_none() && thinking.is_some() {
                bail!("Select an explicit model before setting reasoning");
            }
            if let Some(model) = &model {
                set_optional(&mut settings.selected_thinking_by_model, model.clone(), thinking);
            }
            set_optional(&mut settings.selected_model_by_agent, agent.clone(), model);
            settings.agent = agent;
            settings.timeout_seconds = timeout_seconds;
        }
        NativeAiAssistEdit::Operation { target, agent, model, thinking, instructions } => {
            if !target.allows_selection(agent.as_deref(), &settings.agent) {
                bail!("Select an allowed built-in agent for this operation");
            }
            let model = checked_model(model)?;
            let thinking = checked_thinking(thinking)?;
            if thinking.as_deref().is_some_and(|value| !target.allows_reasoning(value)) {
                bail!("Unsupported Agent Work Report reasoning level");
            }
            let effective_agent = agent.as_deref().unwrap_or(&settings.agent);
            if effective_agent == "custom" && (model.is_some() || thinking.is_some()) {
                bail!("Custom command does not accept model or reasoning overrides");
            }
            let effective_model = model.clone().or_else(|| settings.selected_model_by_agent.get(effective_agent).cloned());
            if thinking.is_some() && effective_model.is_none() {
                bail!("Select an explicit model before setting reasoning");
            }
            let key = target.key();
            if let Some(model) = effective_model {
                let values = settings.selected_thinking_by_operation.entry(key.into()).or_default();
                set_optional(values, model, thinking);
            }
            if agent.is_none() && model.is_none() {
                settings.prompt_settings_by_operation.remove(key);
            } else {
                settings.prompt_settings_by_operation.insert(key.into(), RuntimeAiAssistPromptSettings { agent, model });
            }
            let instructions = instructions.trim();
            if instructions.len() > 16 * 1024 || instructions.contains('\0') {
                bail!("Invalid AI Assist operation instructions");
            }
            set_optional(&mut settings.instructions_by_operation, key.into(),
                (!instructions.is_empty()).then(|| instructions.to_owned()));
        }
        NativeAiAssistEdit::Commit { agent, model, thinking, instructions } => {
            if agent.as_deref().is_some_and(|agent| !is_supported_built_in_ai_assist_agent(agent)) {
                bail!("Select a supported built-in agent or inheritance for Native AI Commit");
            }
            let model = checked_model(model)?;
            let thinking = checked_thinking(thinking)?;
            if thinking.as_deref().is_some_and(|value| {
                !matches!(
                    value,
                    "off"
                        | "on"
                        | "none"
                        | "minimal"
                        | "low"
                        | "medium"
                        | "high"
                        | "xhigh"
                        | "max"
                        | "default"
                )
            }) {
                bail!("Unsupported Native AI Commit reasoning level");
            }
            let effective_agent = agent.as_deref().unwrap_or(&settings.agent);
            let effective_model = model.clone().or_else(|| settings.selected_model_by_agent.get(effective_agent).cloned());
            if thinking.is_some() && effective_model.is_none() {
                bail!("Select an explicit model before setting reasoning");
            }
            if let Some(model) = effective_model {
                let values = settings.selected_thinking_by_operation.entry(COMMIT.into()).or_default();
                set_optional(values, model, thinking);
            }
            if agent.is_none() && model.is_none() {
                settings.prompt_settings_by_operation.remove(COMMIT);
            } else {
                settings.prompt_settings_by_operation.insert(COMMIT.into(), RuntimeAiAssistPromptSettings { agent, model });
            }
            let instructions = instructions.trim();
            if instructions.len() > 16 * 1024 || instructions.contains('\0') {
                bail!("Invalid AI Commit instructions");
            }
            set_optional(&mut settings.instructions_by_operation, COMMIT.into(),
                (!instructions.is_empty()).then(|| instructions.to_owned()));
        }
    }
    let settings = settings.normalized();
    validate_ai_assist_settings(&settings)?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn original() -> RuntimeAiAssistSettings {
        serde_json::from_value(json!({
            "agent":"claude", "customCommand":"private command",
            "selectedModelByAgent":{"claude":"sonnet","pi":"other"},
            "selectedThinkingByModel":{"sonnet":"high","other":"low"},
            "selectedThinkingByOperation":{"commitMessage":{"sonnet":"medium","old":"high"},"agentTitle":{"other":"low"}},
            "instructionsByOperation":{"commitMessage":"old","agentTitle":"private title instructions","branchName":"private unrelated instructions"},
            "promptSettingsByOperation":{"agentTitle":{"agent":"pi","model":"other"},"branchName":{"agent":"claude","model":"sonnet"}}
        })).unwrap()
    }

    #[test]
    fn native_ai_assist_projection_redacts_custom_and_unrelated_instructions() {
        let s = original();
        let v = serde_json::to_string(&NativeAiAssistSnapshot::from_settings(7,true,&s)).unwrap();
        assert!(!v.contains("private command") && !v.contains("private unrelated instructions") && !v.contains("branchName"));
        let snapshot=NativeAiAssistSnapshot::from_settings(7,true,&s);
        assert_eq!(snapshot.operations[&NativeAiAssistOperation::AgentTitle].instructions,"private title instructions");
    }

    #[test]
    fn native_ai_assist_generation_preserves_other_providers_and_operations() {
        let old = original();
        let next = apply_native_ai_assist_edit(old.clone(),NativeAiAssistEdit::Generation {
            agent:"codex".into(),model:"gpt-test".into(),thinking:"high".into(),timeout_seconds:180
        }).unwrap();
        assert_eq!(next.agent,"codex");
        assert_eq!(next.selected_model_by_agent["claude"],"sonnet");
        assert_eq!(next.selected_thinking_by_model["gpt-test"],"high");
        assert_eq!(next.instructions_by_operation,old.instructions_by_operation);
        assert_eq!(next.prompt_settings_by_operation,old.prompt_settings_by_operation);
        assert_eq!(next.selected_thinking_by_operation,old.selected_thinking_by_operation);
        assert_eq!(next.custom_command,old.custom_command);
    }

    #[test]
    fn native_ai_assist_commit_inheritance_updates_only_effective_model() {
        let old = original();
        let next = apply_native_ai_assist_edit(old.clone(), NativeAiAssistEdit::Commit {
            agent:None,model:String::new(),thinking:"xhigh".into(),instructions:" new ".into()
        }).unwrap();
        assert_eq!(next.selected_thinking_by_operation[COMMIT]["sonnet"],"xhigh");
        assert_eq!(next.selected_thinking_by_operation[COMMIT]["old"],"high");
        assert_eq!(next.instructions_by_operation[COMMIT],"new");
        assert_eq!(next.instructions_by_operation["agentTitle"],old.instructions_by_operation["agentTitle"]);
        assert_eq!(next.prompt_settings_by_operation,old.prompt_settings_by_operation);
        assert_eq!(next.selected_thinking_by_model,old.selected_thinking_by_model);
        let cleared = apply_native_ai_assist_edit(next,NativeAiAssistEdit::Commit{
            agent:None,model:String::new(),thinking:String::new(),instructions:String::new()
        }).unwrap();
        assert!(!cleared.instructions_by_operation.contains_key(COMMIT));
        assert!(!cleared.selected_thinking_by_operation[COMMIT].contains_key("sonnet"));
        assert_eq!(cleared.selected_thinking_by_operation[COMMIT]["old"],"high");
    }

    #[test]
    fn native_ai_assist_operation_edits_are_independent_and_project_all_seven() {
        let old = original();
        let mut next = old.clone();
        for target in NativeAiAssistOperation::ALL {
            next = apply_native_ai_assist_edit(next, NativeAiAssistEdit::Operation {
                target, agent: Some("pi".into()), model: "fixture/model".into(),
                thinking: "high".into(), instructions: format!("Instructions for {}", target.key()),
            }).unwrap();
        }
        let snapshot = NativeAiAssistSnapshot::from_settings(8,true,&next);
        assert_eq!(snapshot.operations.len(),7);
        for target in NativeAiAssistOperation::ALL {
            assert_eq!(snapshot.effective_operation_agent(target),"pi");
            assert_eq!(snapshot.effective_operation_model(target),Some("fixture/model"));
            assert_eq!(snapshot.operations[&target].thinking_by_model["fixture/model"],"high");
            assert_eq!(snapshot.operations[&target].instructions,format!("Instructions for {}",target.key()));
        }
        assert_eq!(next.instructions_by_operation[COMMIT],old.instructions_by_operation[COMMIT]);
        assert_eq!(next.instructions_by_operation["branchName"],old.instructions_by_operation["branchName"]);
        assert_eq!(next.prompt_settings_by_operation["branchName"],old.prompt_settings_by_operation["branchName"]);
        assert_eq!(next.selected_thinking_by_operation["agentTitle"]["other"],"low");
        assert_eq!(next.custom_command,old.custom_command);
        let cleared = apply_native_ai_assist_edit(next.clone(), NativeAiAssistEdit::Operation {
            target:NativeAiAssistOperation::ReadingDiff, agent:None, model:String::new(),
            thinking:String::new(),instructions:String::new(),
        }).unwrap();
        assert!(!cleared.prompt_settings_by_operation.contains_key("readingDiff"));
        assert!(!cleared.instructions_by_operation.contains_key("readingDiff"));
        assert_eq!(cleared.prompt_settings_by_operation["mergeConflicts"],next.prompt_settings_by_operation["mergeConflicts"]);
    }

    #[test]
    fn native_ai_assist_reports_and_speech_reject_unsupported_inheritance_without_fallback() {
        let mut old=original();
        old.agent="cursor".into();
        let reports=NativeAiAssistOperation::AgentWorkReport;
        let speech=NativeAiAssistOperation::SpeechMessage;
        let snapshot=NativeAiAssistSnapshot::from_settings(7,true,&old);
        assert_eq!(snapshot.effective_operation_agent(reports),"cursor");
        assert!(!snapshot.operation_agent_available(reports));
        assert!(!snapshot.operation_uses_fallback(reports));
        assert!(snapshot.operation_agent_available(speech));
        let edit=|target,agent:Option<&str>,thinking:&str|NativeAiAssistEdit::Operation{
            target,agent:agent.map(str::to_owned),model:"fixture/model".into(),thinking:thinking.into(),instructions:"synthetic".into(),
        };
        for agent in [None,Some("cursor"),Some("custom"),Some("grok"),Some("copilot")] {
            assert!(apply_native_ai_assist_edit(old.clone(),edit(reports,agent,"low")).is_err());
        }
        assert!(apply_native_ai_assist_edit(old.clone(),edit(reports,Some("pi"),"arbitrary")).is_err());
        for agent in ["codex","claude","pi"] {
            let next=apply_native_ai_assist_edit(old.clone(),edit(reports,Some(agent),"minimal")).unwrap();
            assert_eq!(next.auto_summarize_agent_reports,old.auto_summarize_agent_reports);
            assert_eq!(next.auto_generate_agent_titles,old.auto_generate_agent_titles);
            assert_eq!(next.prompt_settings_by_operation["agentTitle"],old.prompt_settings_by_operation["agentTitle"]);
        }
        old.agent="custom".into();
        assert!(apply_native_ai_assist_edit(old.clone(),edit(speech,None,"low")).is_err());
        assert!(apply_native_ai_assist_edit(old.clone(),edit(speech,Some("custom"),"low")).is_err());
        assert!(apply_native_ai_assist_edit(old,edit(speech,Some("cursor"),"low")).is_ok());
    }

    #[test]
    fn native_ai_assist_diff_only_fallback_matches_classic_and_refuses_unsupported_agent() {
        let mut old = original();
        old.agent = "cursor".into();
        old.selected_model_by_agent.insert("codex".into(),"safe-model".into());
        old.prompt_settings_by_operation.insert("readingDiff".into(),RuntimeAiAssistPromptSettings{
            agent:Some("agy".into()), model:Some("wrong-model".into()),
        });
        let snapshot = NativeAiAssistSnapshot::from_settings(9,true,&old);
        let target=NativeAiAssistOperation::ReadingDiff;
        assert!(snapshot.operation_uses_fallback(target));
        assert_eq!(snapshot.effective_operation_agent(target),"codex");
        assert_eq!(snapshot.effective_operation_model(target),Some("safe-model"));
        for agent in [None,Some("custom".into()),Some("cursor".into()),Some("agy".into())] {
            assert!(apply_native_ai_assist_edit(old.clone(),NativeAiAssistEdit::Operation{
                target,agent,model:String::new(),thinking:String::new(),instructions:String::new()
            }).is_err());
        }
        assert!(apply_native_ai_assist_edit(old.clone(),NativeAiAssistEdit::Operation{
            target,agent:Some("codex".into()),model:"m&unsafe".into(),thinking:String::new(),instructions:String::new()
        }).is_err());
        // A legacy custom prompt has no Classic AgentType. If the global
        // built-in Agent is diff-only capable, inherit it rather than force Codex.
        old.agent="pi".into();
        old.prompt_settings_by_operation.insert(target.key().into(),RuntimeAiAssistPromptSettings{
            agent:Some("custom".into()),model:None,
        });
        let snapshot=NativeAiAssistSnapshot::from_settings(10,true,&old);
        assert!(!snapshot.operation_uses_fallback(target));
        assert_eq!(snapshot.effective_operation_agent(target),"pi");
        assert_eq!(snapshot.effective_operation_model(target),Some("other"));
    }

    #[test]
    fn native_ai_assist_summary_test_uses_saved_host_identity_and_defaults() {
        let mut settings=RuntimeAiAssistSettings::default();
        settings.auto_summarize_agent_reports=false;
        for (agent,expected) in [("codex","gpt-5.5"),("claude","sonnet"),("pi","")] {
            settings.agent=agent.into();
            let request=NativeAiAssistSnapshot::from_settings(10,true,&settings).summary_model_test_request().unwrap();
            assert_eq!((request.revision,request.agent.as_str(),request.model.as_str()),(10,agent,expected));
        }
        settings.selected_model_by_agent.insert("pi".into(),"fixture/global".into());
        settings.selected_thinking_by_model.insert("fixture/global".into(),"medium".into());
        let request=NativeAiAssistSnapshot::from_settings(11,true,&settings).summary_model_test_request().unwrap();
        assert_eq!((request.model.as_str(),request.thinking.as_deref()),("fixture/global",Some("medium")));
        settings.prompt_settings_by_operation.insert("agentWorkReport".into(),RuntimeAiAssistPromptSettings{
            agent:Some("pi".into()),model:Some("fixture/report".into()),
        });
        settings.selected_thinking_by_operation.entry("agentWorkReport".into()).or_default().insert("fixture/report".into(),"low".into());
        let request=NativeAiAssistSnapshot::from_settings(12,true,&settings).summary_model_test_request().unwrap();
        assert_eq!((request.model.as_str(),request.thinking.as_deref()),("fixture/report",Some("low")));
        assert!(NativeAiAssistSnapshot::from_settings(12,false,&settings).summary_model_test_request().is_none());
        settings.enabled=false;
        assert!(NativeAiAssistSnapshot::from_settings(12,true,&settings).summary_model_test_request().is_none());
        settings.enabled=true;
        settings.prompt_settings_by_operation.get_mut("agentWorkReport").unwrap().agent=Some("cursor".into());
        assert!(NativeAiAssistSnapshot::from_settings(12,true,&settings).summary_model_test_request().is_none());
        settings.prompt_settings_by_operation.get_mut("agentWorkReport").unwrap().agent=Some("pi".into());
        settings.prompt_settings_by_operation.get_mut("agentWorkReport").unwrap().model=Some("--unsafe".into());
        assert!(NativeAiAssistSnapshot::from_settings(12,true,&settings).summary_model_test_request().is_none());
    }

    #[test]
    fn native_ai_assist_rejects_invalid_edits_and_keeps_other_flags() {
        let old = original();
        let next = apply_native_ai_assist_edit(old.clone(),NativeAiAssistEdit::SetEnabled{enabled:false}).unwrap();
        assert_eq!(next,RuntimeAiAssistSettings{enabled:false,..old.clone()});
        for (agent,model,thinking,timeout_seconds) in [("custom","m","high",120),("codex","--flag","high",120),("codex","","high",120),("codex","m","high",601)] {
            assert!(apply_native_ai_assist_edit(old.clone(),NativeAiAssistEdit::Generation{agent:agent.into(),model:model.into(),thinking:thinking.into(),timeout_seconds}).is_err());
        }
        assert!(serde_json::from_value::<NativeAiAssistEdit>(json!({"operation":"setEnabled","enabled":true,"customCommand":"bad"})).is_err());
    }
}
