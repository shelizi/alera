//! Settings skills install/update. Use the Host's existing local installer,
//! not an Agent PTY, so commands cannot be injected into an active conversation.
use super::*;
use alera_gpui_desktop::skill_install::{self,Runner,SkillScope};
use serde_json::Value;

#[derive(Default)]
pub(super) struct SkillInstallUi {
    runners:[Runner;4],
    pending:Option<(SkillScope,Runner)>,
    running:Option<SkillScope>,
    last_scope:Option<SkillScope>,
    results:Vec<Value>,
    unknown:Option<String>,
    status:String,
    show_output:bool,
}
fn index(scope:SkillScope)->usize{match scope{SkillScope::All=>0,SkillScope::Cli=>1,SkillScope::AgentProfiles=>2,SkillScope::Orchestration=>3}}
impl SkillInstallUi {
    fn runner(&self,scope:SkillScope)->Runner{self.runners[index(scope)]}
}

impl Workbench {
    fn install_native_skills(&mut self,scope:SkillScope,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("agents")||self.skill_install_ui.running.is_some()||self.skill_install_ui.unknown.is_some(){return;}
        let runner=self.skill_install_ui.runner(scope);
        if self.skill_install_ui.pending!=Some((scope,runner)){
            self.skill_install_ui.pending=Some((scope,runner));
            self.skill_install_ui.status="Review the command. Confirm to install/update the listed Codex skills globally.".into();
            cx.notify();return;
        }
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.skill_install_ui.status="Local Runtime Host or CLI unavailable.".into();cx.notify();return;
        };
        let state=&mut self.skill_install_ui;
        state.pending=None;state.running=Some(scope);state.last_scope=Some(scope);
        state.results.clear();state.show_output=false;
        state.status=format!("Installing {}…",scope.title());cx.notify();
        cx.spawn(async move|owner,cx|{
            for &skill in scope.skills(){
                let active=owner.update(cx,|view,cx|{
                    view.skill_install_ui.status=format!("Installing {}…",skill_install::package(skill).unwrap_or(skill));
                    cx.notify();
                }).is_ok();
                if !active{return;}
                let bridge=bridge.clone();
                let result=cx.background_spawn(async move{bridge.install_skill(skill,runner.id())}).await;
                let keep_going=owner.update(cx,|view,cx|{
                    let state=&mut view.skill_install_ui;
                    match result{
                        Ok(result)=>{state.results.push(result);cx.notify();true}
                        Err(_)=>{
                            state.unknown=Some(skill_install::package(skill).unwrap_or(skill).to_owned());
                            state.running=None;
                            state.status="Installation result not confirmed. The Host operation may still be running. Inspect the installation before retrying.".into();
                            cx.notify();false
                        }
                    }
                }).unwrap_or(false);
                if !keep_going{return;}
            }
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.skill_install_ui;
                state.running=None;
                let passed=state.results.iter().filter(|v|v["succeeded"]==true).count();
                let hook_warning=state.results.iter().find(|v|v["skill"]=="orchestration"&&v["succeeded"]==true)
                    .map(|v|match v["hookWarningCount"].as_u64(){Some(0)=>" · Hook reconciliation completed".to_owned(),Some(n)=>format!(" · {n} hook warnings"),None=>" · Hook reconciliation unconfirmed".to_owned()}).unwrap_or_default();
                state.status=format!("{passed}/{} skills installed or updated{hook_warning}",state.results.len());
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_native_skill_install(&self,title:&str,cx:&mut Context<Self>)->gpui::AnyElement{
        let Some(scope)=SkillScope::from_title(title)else{return div().into_any_element();};
        let state=&self.skill_install_ui;
        let runner=state.runner(scope);
        let ready=state.running.is_none()&&state.unknown.is_none();
        let confirm=state.pending==Some((scope,runner));
        let command=skill_install::install_command(scope,runner,cfg!(windows));
        let copy=command.clone();
        let mut panel=div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(self.settings_menu_locale,title)))
            .child(div().text_xs().text_color(rgb(MUTED)).child(if scope==SkillScope::All{"Install or update the CLI and Orchestration skills. The extra Agent Profiles skill is separate."}else{"Install or update the selected skill in the local user's Codex skill directory."}))
            .child(div().flex().flex_wrap().gap_1().children([Runner::Auto,Runner::Npx,Runner::Bunx].into_iter().map(|choice|{
                native_components::compact_action(format!("skill-{}-runner-{}",scope.id(),choice.id()),if runner==choice{format!("{} ✓",choice.label())}else{choice.label().to_owned()},ready&&runner!=choice)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if view.skill_install_ui.running.is_some()||view.skill_install_ui.unknown.is_some(){return;}
                        view.skill_install_ui.runners[index(scope)]=choice;
                        view.skill_install_ui.pending=None;cx.notify();
                    }))
            })))
            .child(div().text_xs().text_color(rgb(MUTED)).child(command))
            .child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action(format!("skill-copy-{}",scope.id()),"Copy",true)
                    .on_click(cx.listener(move|_,_,_,cx|cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone())))))
                .child(native_components::compact_action(format!("skill-install-{}",scope.id()),if state.running==Some(scope){"Running…"}else if confirm{"Confirm Install"}else{"Install / Update"},ready)
                    .on_click(cx.listener(move|view,_,_,cx|view.install_native_skills(scope,cx)))));
        if confirm {
            panel=panel.child(native_components::compact_action(format!("skill-cancel-{}",scope.id()),"Cancel",ready)
                .on_click(cx.listener(|view,_,_,cx|{view.skill_install_ui.pending=None;cx.notify();})));
        }
        if state.last_scope==Some(scope)||confirm{
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone()));
            for result in &state.results{
                let skill=result["skill"].as_str().and_then(skill_install::package).unwrap_or("Skill");
                let status=if result["succeeded"]==true{"Installed / updated"}else{"Failed"};
                panel=panel.child(div().flex().justify_between().gap_2()
                    .child(div().text_sm().child(skill)).child(div().text_xs().text_color(rgb(MUTED)).child(status)));
                if result["skill"]=="orchestration"&&result["succeeded"]==true{
                    panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(match result["hookWarningCount"].as_u64(){
                        Some(0)=>"Hook reconciliation completed.".to_owned(),
                        Some(n)=>format!("Hook reconciliation returned {n} warning(s). Review Host logs."),
                        None=>"Hook reconciliation not confirmed.".into(),
                    }));
                }
            }
            if !state.results.is_empty(){
                panel=panel.child(native_components::compact_action(format!("skill-output-{}",scope.id()),if state.show_output{"Hide Output"}else{"View Output"},true)
                    .on_click(cx.listener(|view,_,_,cx|{view.skill_install_ui.show_output=!view.skill_install_ui.show_output;cx.notify();})));
                if state.show_output {
                    for result in &state.results{
                        let name=result["skill"].as_str().and_then(skill_install::package).unwrap_or("Skill");
                        for attempt in result["attempts"].as_array().into_iter().flatten(){
                            let detail=attempt["output"].as_str().unwrap_or("");
                            panel=panel.child(div().p_2().border_1().border_color(rgb(BORDER)).flex().flex_col().gap_1()
                                .child(div().text_xs().child(format!("{name} · {} · exit {}",attempt["runner"].as_str().unwrap_or("?"),attempt["exitCode"])))
                                .child(div().text_xs().text_color(rgb(MUTED)).child(if detail.is_empty(){"(No output)".to_owned()}else{detail.to_owned()})));
                        }
                    }
                }
            }
        }
        if state.unknown.is_some(){
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("An installer outcome is unknown. Automatic retry is disabled for this app session."));
        }
        panel.into_any_element()
    }
}
