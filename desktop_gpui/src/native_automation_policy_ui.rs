//! Classic's automation policy switches in Agent Profile and Project settings.
//! They load by themselves and every switch saves at once.
use super::*;

#[derive(Default)]
pub(super) struct AutomationPolicyEditor{
    scope:Option<(&'static str,String)>,
    busy:bool,
    /// The last policy the Host confirmed; a save must still find it there.
    confirmed:Option<Value>,
}
impl AutomationPolicyEditor{
    fn matches(&self,kind:&str,id:&str)->bool{
        self.scope.as_ref().is_some_and(|(k,i)|*k==kind&&i==id)
    }
}

impl Workbench{
    fn automation_policy_selected(&self,kind:&str,id:&str)->bool{
        match kind{
            "agent"=>self.agent_selected_profile.as_deref()==Some(id)&&self.agent_profiles.iter().any(|p|p.id==id),
            "project"=>self.runtime_catalog.as_ref().is_some_and(|catalog|{
                alera_gpui_desktop::project_settings_preview::selected_project_for_settings(catalog,self.model.root(),self.project_settings_selected_project_id.as_deref())==Some(id)
                    &&catalog.projects.iter().any(|p|p.id==id)
            }),
            _=>false,
        }
    }
    fn request_automation_policy(&mut self,kind:&'static str,id:String,change:Option<(&'static str,bool)>,cx:&mut Context<Self>){
        if self.automations_ui.policy_editor.busy||!self.automation_policy_selected(kind,&id){return;}
        let request=match change{
            None=>None,
            Some((key,value))=>{
                let editor=&self.automations_ui.policy_editor;
                let Some(confirmed)=editor.confirmed.as_ref().filter(|_|editor.matches(kind,&id))else{return;};
                let mut policy=confirmed["policy"].clone();
                policy[key]=json!(value);
                Some(json!({"expected":confirmed,"policy":policy}))
            }
        };
        let bridge=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok());
        let editor=&mut self.automations_ui.policy_editor;
        editor.scope=Some((kind,id.clone()));
        let Some(bridge)=bridge else{editor.confirmed=None;cx.notify();return;};
        editor.busy=true;
        // Show the switch where the user put it while the Host confirms it.
        match request.as_ref(){
            Some(request)=>if let Some(confirmed)=editor.confirmed.as_mut(){confirmed["policy"]=request["policy"].clone();},
            None=>editor.confirmed=None,
        }
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let saving=request.is_some();
            let result=cx.background_spawn(async move{bridge.automation_policy_settings(kind,&id,request.as_ref())}).await;
            let _=owner.update(cx,|view,cx|{
                view.automations_ui.policy_editor.busy=false;
                if result.is_err()&&saving{view.automation_notice(ToastTone::Error,"Automation policy was not saved. Try again.",cx);}
                view.automations_ui.policy_editor.confirmed=result.ok();
                cx.notify();
            });
        }).detach();
    }
    pub(crate) fn render_automation_policy_settings(&self,kind:&'static str,id:&str,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let editor=&self.automations_ui.policy_editor;
        let current=editor.matches(kind,id);
        if !current&&!editor.busy{
            let (owner,id)=(cx.entity().downgrade(),id.to_owned());
            cx.defer(move|cx|{let _=owner.update(cx,|view,cx|{
                if !view.automations_ui.policy_editor.matches(kind,&id){view.request_automation_policy(kind,id,None,cx);}
            });});
        }
        let (title,description,rows):(_,_,&[(&'static str,&str,&str)])=if kind=="agent"{
            ("Automation Permissions","Choose whether this profile may administer active definitions and whether it may execute them.",&[
                ("mayActivateOrEditActive","May Activate Or Edit Active Automations","Allow a managed agent using this profile to activate or edit an active definition."),
                ("mayExecute","May Execute Automations","Opt this profile into scheduled and manual automation execution."),
            ])
        }else{
            ("Automation Policy","Repository declaration is read from alera.toml. Local approval can only restrict execution.",&[
                ("restrictive","Require Local Approval","Require an explicit human approval in addition to the repository declaration."),
                ("localApproved","Local Approval Granted","Grant the local approval required by a restrictive project policy."),
            ])
        };
        let mut group=div().w_full().rounded(px(10.0)).border_1().border_color(rgb(BORDER)).bg(rgb(PANEL)).flex().flex_col();
        let row=|element:gpui::Div|element.px(px(16.0)).py(px(12.0));
        match editor.confirmed.as_ref().filter(|_|current){
            Some(confirmed)=>{
                if kind=="project"{
                    let declared=confirmed["repoDeclared"]==true;
                    group=group.child(row(div()).flex().flex_col().gap(px(2.0))
                        .child(div().flex().items_center().gap_2()
                            .child(icon(if declared{UiIcon::Success}else{UiIcon::Warning},15.0,if declared{AGENT_DONE}else{AGENT_WAITING}))
                            .child(div().text_sm().child(tr(locale,"Repository Declares Automations"))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,if declared{"The repository declares automation use in alera.toml."}else{"Add an automation declaration to alera.toml before execution."}))));
                }
                for (index,(key,label,help)) in rows.iter().copied().enumerate(){
                    let target=id.to_owned();
                    let line=switch_row(format!("automation-policy-{kind}-{key}"),tr(locale,label),Some(tr(locale,help)),
                        confirmed["policy"][key]==true,!editor.busy,
                        move|view,checked,cx|view.request_automation_policy(kind,target.clone(),Some((key,checked)),cx),cx);
                    group=group.child(row(line).when(index>0||kind=="project",|line|line.border_t_1().border_color(rgb(BORDER))));
                }
            }
            None if editor.busy||!current=>group=group.child(row(div()).text_sm().text_color(rgb(MUTED)).child(tr(locale,"Loading automation policy..."))),
            None=>{
                let target=id.to_owned();
                group=group.child(row(div()).flex().items_center().justify_between().gap_3()
                    .child(div().text_sm().child(tr(locale,if kind=="agent"{"Automation Policy Unavailable"}else{"Project Automation Policy Unavailable"})))
                    .child(native_components::action_button(format!("automation-policy-retry-{kind}"),tr(locale,"Retry"),false,false)
                        .on_click(cx.listener(move|view,_,_,cx|view.request_automation_policy(kind,target.clone(),None,cx)))));
            }
        }
        div().mt_3().flex().flex_col().gap_2()
            .child(div().text_sm().font_weight(gpui::FontWeight::MEDIUM).child(tr(locale,title)))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,description)))
            .child(group).into_any_element()
    }
}
