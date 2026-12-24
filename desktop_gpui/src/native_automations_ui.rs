//! Classic automation catalog: state, Host requests and the dialog itself.
//! The catalog panes, choices, editor, transfer and policy views are siblings.
use super::*;
use alera_gpui_desktop::visual_tokens::AGENT_WORKING;
use alera_gpui_desktop::workbench_toast::ToastTone;
use gpui_kit::component::switch::Switch;
use serde_json::{json,Value};
use std::rc::Rc;
#[path = "native_automation_fields.rs"]
mod fields;
use fields::{empty_state,labelled,picker,prompt_preview,prompt_template_error,switch_row,PickerOption};
#[path = "native_automation_catalog_ui.rs"]
mod catalog_ui;
#[path = "native_automation_detail_ui.rs"]
mod detail_ui;
#[path = "native_automation_choice_ui.rs"]
mod choice_ui;
use choice_ui::ManualRunChoice;
#[path = "native_automation_editor_ui.rs"]
mod editor_ui;
use editor_ui::AutomationEditor;
#[path = "native_automation_transfer_ui.rs"]
mod transfer_ui;
use transfer_ui::ImportUi;
#[path = "native_automation_policy_ui.rs"]
mod policy_ui;
use policy_ui::AutomationPolicyEditor;

#[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
#[path = "native_automation_smoke.rs"]
pub(super) mod smoke;

const DIALOG_WIDTH:f32=1180.0;
const DIALOG_HEIGHT:f32=680.0;
/// Statuses a run can still leave. Every other status is final.
const ACTIVE_RUN:[&str;4]=["pending","dispatching","dispatched","waitingForUser"];

fn automation_matches_filters(row:&Value,state:&str,project:Option<&str>,profile:Option<&str>,tag:Option<&str>,query:&str)->bool{
    (state.is_empty()||row["state"]==state)
        &&project.is_none_or(|id|row["projectId"]==id)
        &&profile.is_none_or(|id|row["profileId"]==id)
        &&tag.is_none_or(|id|row["tagIds"].as_array().is_some_and(|tags|tags.iter().any(|t|t==id)))
        &&(query.is_empty()||["name","slug","description"].iter().any(|key|row[*key].as_str().is_some_and(|s|s.to_lowercase().contains(query))))
}
#[cfg(test)]
#[test]
fn automation_filters_combine_scopes_and_slug_search(){
    let row=json!({"state":"active","projectId":"p","profileId":"a","tagIds":["x","y"],"name":"Review","slug":"daily-check","description":"Example"});
    assert!(automation_matches_filters(&row,"active",Some("p"),Some("a"),Some("y"),"daily"));
    assert!(!automation_matches_filters(&row,"paused",Some("p"),Some("a"),Some("y"),"daily"));
    assert!(!automation_matches_filters(&row,"",Some("other"),None,None,""));
    assert!(!automation_matches_filters(&row,"",None,Some("other"),None,""));
    assert!(!automation_matches_filters(&row,"",None,None,Some("z"),""));
    assert!(automation_matches_filters(&row,"",None,None,None,"example"));
}
fn automation_change_allowed(detail:&Value,op:&str)->bool{
    let row=&detail["automation"];
    let state=row["state"].as_str().unwrap_or_default();
    let closed=row["circuitOpened"]!=true;
    match op{
        "approve"=>matches!(state,"draft"|"paused"|"blocked")&&row["approved"]!=true&&closed&&detail["definition"].is_object(),
        "runNow"=>matches!(state,"draft"|"active"|"paused"|"blocked")&&closed&&detail["definition"].is_object(),
        "edit"=>!matches!(state,"archived"|"trashed")&&detail["definition"].is_object(),
        "trash"=>matches!(state,"draft"|"active"|"paused"|"blocked"),
        "restore"=>state=="trashed",
        "pause"|"pauseCancel"=>state=="active",
        "resume"=>matches!(state,"paused"|"draft")&&row["approved"]==true&&closed,
        _=>false,
    }
}
#[cfg(test)]
#[test]
fn automation_actions_follow_the_state_the_host_accepts(){
    let detail=|state:&str,approved:bool,opened:bool|json!({"definition":{},"automation":{"state":state,"approved":approved,"circuitOpened":opened}});
    let allowed=|detail:&Value|["approve","runNow","edit","trash","restore","pause","resume"].into_iter()
        .filter(|op|automation_change_allowed(detail,op)).collect::<Vec<_>>();
    assert_eq!(allowed(&detail("draft",false,false)),["approve","runNow","edit","trash"]);
    assert_eq!(allowed(&detail("active",true,false)),["runNow","edit","trash","pause"]);
    assert_eq!(allowed(&detail("paused",true,false)),["runNow","edit","trash","resume"]);
    assert_eq!(allowed(&detail("paused",true,true)),["edit","trash"]);
    assert_eq!(allowed(&detail("trashed",false,false)),["restore"]);
}

pub(super) struct AutomationsUi{
    open:bool,
    busy:bool,
    /// The last catalog request failed, so the lists say nothing about the Host.
    failed:bool,
    rows:Vec<Value>,
    selected:Option<String>,
    detail:Option<Value>,
    include_trashed:bool,
    state_filter:Option<String>,
    project_filter:Option<String>,
    profile_filter:Option<String>,
    tag_filter:Option<String>,
    search:Entity<QuickOpenInput>,
    tab:&'static str,
    editor:Option<AutomationEditor>,
    manual_choice:Option<ManualRunChoice>,
    transfer:Option<ImportUi>,
    policy_editor:AutomationPolicyEditor,
}
impl AutomationsUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        let search=cx.new(|cx|QuickOpenInput::with_placeholder("",cx));
        cx.observe(&search,|view,_,cx|{view.sync_automation_selection(cx);cx.notify();}).detach();
        Self{open:false,busy:false,failed:false,rows:Vec::new(),selected:None,detail:None,include_trashed:false,
            state_filter:None,project_filter:None,profile_filter:None,tag_filter:None,search,tab:"Overview",
            editor:None,manual_choice:None,transfer:None,policy_editor:AutomationPolicyEditor::default()}
    }
    fn matches(&self,row:&Value,cx:&App)->bool{
        automation_matches_filters(row,self.state_filter.as_deref().unwrap_or(""),self.project_filter.as_deref(),
            self.profile_filter.as_deref(),self.tag_filter.as_deref(),&self.search.read(cx).query().trim().to_lowercase())
    }
}
impl Workbench{
    fn automation_notice(&mut self,tone:ToastTone,message:&str,cx:&mut Context<Self>){
        let text=tr(self.settings_menu_locale,message);
        self.show_toast(tone,text,cx);
    }
    pub(super) fn open_automations(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.open{return;}
        self.automations_ui.open=true;
        let label=tr(self.settings_menu_locale,"Search");
        self.automations_ui.search.update(cx,|input,cx|input.set_placeholder(label,cx));
        self.refresh_automations(cx);
        let owner=cx.entity().downgrade();
        window.open_dialog(cx,move|dialog,window,cx|{
            let height=(f32::from(window.viewport_size().height)-72.0).clamp(240.0,DIALOG_HEIGHT);
            let content=owner.upgrade().map(|entity|entity.update(cx,|view,cx|view.render_automations(height,cx)))
                .unwrap_or_else(||div().into_any_element());
            let close=owner.clone();
            dialog.font_family("Inter").w(px(DIALOG_WIDTH)).p(px(20.0)).centered().close_button(false).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move|_,_,cx|{
                    let _=close.update(cx,|view,cx|{view.automations_ui.open=false;cx.notify();});
                    true
                }).child(content)
        });
    }
    /// A Classic child dialog above the catalog. It cannot be dismissed while
    /// a request is running, so a finished request always closes its own layer.
    fn open_automation_layer(&mut self,title:&str,width:f32,render:fn(&Self,f32,&mut Context<Self>)->gpui::AnyElement,window:&mut Window,cx:&mut Context<Self>){
        let title=tr(self.settings_menu_locale,title);
        let owner=cx.entity().downgrade();
        window.open_dialog(cx,move|dialog,window,cx|{
            let height=(f32::from(window.viewport_size().height)-200.0).clamp(160.0,400.0);
            let content=owner.upgrade().map(|entity|entity.update(cx,|view,cx|render(view,height,cx)))
                .unwrap_or_else(||div().into_any_element());
            let guard=owner.clone();
            dialog.font_family("Inter").title(title.clone()).w(px(width)).centered().close_button(false).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move|_,_,cx|guard.upgrade().is_none_or(|view|!view.read(cx).automations_ui.busy))
                .child(content)
        });
        cx.notify();
    }
    fn refresh_automations(&mut self,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let selected=self.automations_ui.selected.clone();
        self.run_automation_catalog("list",selected,None,cx);
    }
    fn select_automation(&mut self,id:String,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        self.automations_ui.selected=Some(id.clone());
        self.automations_ui.detail=None;
        self.run_automation_catalog("show",Some(id),None,cx);
    }
    /// Classic always details one of the rows that are on screen.
    fn sync_automation_selection(&mut self,cx:&mut Context<Self>){
        let state=&self.automations_ui;
        if !state.open||state.busy||state.failed{return;}
        let visible=|row:&&Value|state.matches(row,cx);
        if state.rows.iter().filter(visible).any(|row|row["id"].as_str()==state.selected.as_deref()){return;}
        let first=state.rows.iter().find(visible).and_then(|row|row["id"].as_str()).map(str::to_owned);
        match first{
            Some(id)=>self.select_automation(id,cx),
            None=>{self.automations_ui.selected=None;self.automations_ui.detail=None;cx.notify();}
        }
    }
    fn run_automation_catalog(&mut self,op:&str,id:Option<String>,review:Option<Value>,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.automations_ui.failed=true;cx.notify();return;
        };
        let state=&mut self.automations_ui;
        state.busy=true;
        let include=state.include_trashed;
        let op=op.to_owned();cx.notify();
        cx.spawn(async move|owner,cx|{
            let (op,result,rows)=cx.background_spawn(async move{
                if op=="list"{
                    let list=bridge.automations("list",None,None,include);
                    let (detail,rows)=match list{
                        Ok(list)=>{
                            let target=id.as_deref().filter(|id|list["items"].as_array().is_some_and(|rows|rows.iter().any(|row|row["id"]==*id)))
                                .or_else(||list["items"].as_array().and_then(|rows|rows.first()).and_then(|row|row["id"].as_str()));
                            let detail=target.map(|id|bridge.automations("show",Some(id),None,include)).transpose();
                            (detail,Some(list))
                        }
                        Err(e)=>(Err(e),None),
                    };
                    (op,detail,rows)
                }else{
                    let detail=if matches!(op.as_str(),"cancelRun"|"resumeWaiting"|"extendWaiting"){
                        match (id.as_deref(),review.as_ref()){
                            (Some(id),Some(run))=>bridge.automation_run_action(&op,id,run).map(Some),
                            _=>Err(std::io::Error::other("Missing reviewed run")),
                        }
                    }else{bridge.automations(&op,id.as_deref(),review.as_ref(),include).map(Some)};
                    (op,detail,None)
                }
            }).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;
                state.busy=false;
                if let Some(list)=rows{
                    state.rows=list["items"].as_array().cloned().unwrap_or_default();
                }
                match result{
                    Ok(detail)=>{
                        state.failed=false;
                        if let Some(row)=detail.as_ref().map(|d|&d["automation"]){
                            state.selected=row["id"].as_str().map(str::to_owned);
                            if let Some(existing)=state.rows.iter_mut().find(|r|r["id"]==row["id"]){*existing=row.clone();}
                        }else{state.selected=None;}
                        state.detail=detail;
                        if op=="trash"&&!state.include_trashed{state.rows.retain(|r|r["state"]!="trashed");}
                        let message=match op.as_str(){
                            "pause"|"pauseCancel"=>"Automation paused",
                            "resume"=>"Automation resumed",
                            "approve"=>"Automation approved",
                            "trash"=>"Automation moved to trash",
                            "restore"=>"Automation restored as a draft",
                            "cancelRun"=>"Automation cancellation requested",
                            "resumeWaiting"=>"Waiting run resumed",
                            "extendWaiting"=>"Waiting run extended",
                            _=>"",
                        };
                        if !message.is_empty(){view.automation_notice(ToastTone::Success,message,cx);}
                    }
                    Err(_)=>{
                        state.detail=None;
                        if op=="list"{state.rows.clear();state.selected=None;state.failed=true;}
                        else if op!="show"{view.automation_notice(ToastTone::Error,"The operation was not confirmed. Refresh before trying again.",cx);}
                    }
                }
                view.sync_automation_selection(cx);
                cx.notify();
            });
        }).detach();
    }
    /// The reviewed revision travels with the request; the Host refuses it if
    /// the definition changed in the meantime.
    fn change_automation_state(&mut self,op:&str,cx:&mut Context<Self>){
        let state=&self.automations_ui;
        if !state.open||state.busy{return;}
        let Some(detail)=state.detail.as_ref()else{return;};
        if !automation_change_allowed(detail,op){return;}
        let row=detail["automation"].clone();
        let Some(id)=row["id"].as_str().map(str::to_owned)else{return;};
        self.run_automation_catalog(op,Some(id),Some(row),cx);
    }
    fn change_automation_run(&mut self,op:&str,review:&Value,cx:&mut Context<Self>){
        let state=&self.automations_ui;
        if !state.open||state.busy||state.tab!="Runs"{return;}
        let Some(detail)=state.detail.as_ref()else{return;};
        let Some(id)=detail["automation"]["id"].as_str().map(str::to_owned)else{return;};
        let Some(run)=detail["runs"].as_array().and_then(|runs|runs.iter().find(|r|r["id"]==review["id"]&&r["controlToken"]==review["controlToken"]))else{return;};
        if !run["controlToken"].is_string()||run["cancelRequested"]==true{return;}
        let eligible=match op{
            "cancelRun"=>run["status"].as_str().is_some_and(|s|ACTIVE_RUN.contains(&s)),
            "resumeWaiting"|"extendWaiting"=>run["status"]=="waitingForUser",
            _=>false,
        };
        if eligible{self.run_automation_catalog(op,Some(id),Some(run.clone()),cx);}
    }
}
