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
            self.skill_install_ui.status="Review the command, then confirm to install or update these Codex skills for this user.".into();
            cx.notify();return;
        }
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.skill_install_ui.status="Local Runtime Host or CLI unavailable.".into();cx.notify();return;
        };
        let state=&mut self.skill_install_ui;
        state.pending=None;state.running=Some(scope);state.last_scope=Some(scope);
        state.results.clear();state.show_output=false;
        state.status="Installing…".into();cx.notify();
        cx.spawn(async move|owner,cx|{
            for &skill in scope.skills(){
                let active=owner.update(cx,|_,cx|{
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
                            state.status="The installation result is unknown and may still be running. Check the installation before trying again.".into();
                            cx.notify();false
                        }
                    }
                }).unwrap_or(false);
                if !keep_going{return;}
            }
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.skill_install_ui;
                state.running=None;
                state.status="Installation finished.".into();
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_native_skill_install(&self,title:&str,cx:&mut Context<Self>)->gpui::AnyElement{
        let Some(scope)=SkillScope::from_title(title)else{return div().into_any_element();};
        let locale=self.settings_menu_locale;
        let state=&self.skill_install_ui;
        let runner=state.runner(scope);
        let ready=state.running.is_none()&&state.unknown.is_none();
        let confirm=state.pending==Some((scope,runner));
        let command=skill_install::install_command(scope,runner,cfg!(windows));
        let copy=command.clone();
        let mut panel=div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(locale,title)))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,if scope==SkillScope::All{"Install or update the CLI and Orchestration skills. The extra Agent Profiles skill is separate."}else{"Install or update the selected skill in the local user's Codex skill directory."})))
            .child(div().flex().flex_wrap().gap_1().children([Runner::Auto,Runner::Npx,Runner::Bunx].into_iter().map(|choice|{
                native_components::compact_action(format!("skill-{}-runner-{}",scope.id(),choice.id()),if runner==choice{format!("{} ✓",tr(locale,choice.label()))}else{tr(locale,choice.label()).to_string()},ready&&runner!=choice)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if view.skill_install_ui.running.is_some()||view.skill_install_ui.unknown.is_some(){return;}
                        view.skill_install_ui.runners[index(scope)]=choice;
                        view.skill_install_ui.pending=None;cx.notify();
                    }))
            })))
            .child(div().text_xs().text_color(rgb(MUTED)).child(command))
            .child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action(format!("skill-copy-{}",scope.id()),tr(locale,"Copy"),true)
                    .on_click(cx.listener(move|_,_,_,cx|cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone())))))
                .child(native_components::compact_action(format!("skill-install-{}",scope.id()),tr(locale,if state.running==Some(scope){"Installing…"}else if confirm{"Confirm Install"}else{"Install / Update"}),ready)
                    .on_click(cx.listener(move|view,_,_,cx|view.install_native_skills(scope,cx)))));
        if confirm {
            panel=panel.child(native_components::compact_action(format!("skill-cancel-{}",scope.id()),tr(locale,"Cancel"),ready)
                .on_click(cx.listener(|view,_,_,cx|{view.skill_install_ui.pending=None;cx.notify();})));
        }
        if state.last_scope==Some(scope)||confirm{
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &state.status)));
            for result in &state.results{
                let skill=result["skill"].as_str().and_then(skill_install::package).unwrap_or("Skill");
                let status=tr(locale,if result["succeeded"]==true{"Installed or updated"}else{"Failed"});
                panel=panel.child(div().flex().justify_between().gap_2()
                    .child(div().text_sm().child(skill)).child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &status))));
                if result["skill"]=="orchestration"&&result["succeeded"]==true{
                    panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,match result["hookWarningCount"].as_u64(){
                        Some(0)=>"Status hooks were reapplied.",
                        Some(_)=>"Status hooks were reapplied with warnings. Check the Host logs.",
                        None=>"It is not confirmed that status hooks were reapplied.",
                    })));
                }
            }
            if !state.results.is_empty(){
                panel=panel.child(native_components::compact_action(format!("skill-output-{}",scope.id()),tr(locale,if state.show_output{"Hide Output"}else{"View Output"}),true)
                    .on_click(cx.listener(|view,_,_,cx|{view.skill_install_ui.show_output=!view.skill_install_ui.show_output;cx.notify();})));
                if state.show_output {
                    for result in &state.results{
                        let name=result["skill"].as_str().and_then(skill_install::package).unwrap_or("Skill");
                        for attempt in result["attempts"].as_array().into_iter().flatten(){
                            let detail=attempt["output"].as_str().unwrap_or("");
                            panel=panel.child(div().p_2().border_1().border_color(rgb(BORDER)).flex().flex_col().gap_1()
                                .child(div().text_xs().child(tr_message(locale, &format!("{name} · {} · exit {}",attempt["runner"].as_str().unwrap_or("?"),attempt["exitCode"]))))
                                .child(div().text_xs().text_color(rgb(MUTED)).child(if detail.is_empty(){tr(locale,"(No output)")}else{detail.to_owned()})));
                        }
                    }
                }
            }
        }
        if state.unknown.is_some(){
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,"An installation result is unknown, so installing again is off until Alera restarts.")));
        }
        panel.into_any_element()
    }
}
