//! Classic automation catalog, review and schedule-state controls.
use super::*;
use serde_json::{json,Value};
#[path = "native_automation_editor_ui.rs"]
mod editor_ui;
use editor_ui::AutomationEditor;

struct ManualRunChoice{
    review:Value,
    precheck:bool,
    overlap:&'static str,
    mode:&'static str,
}
pub(super) struct AutomationsUi{
    open:bool,
    busy:bool,
    rows:Vec<Value>,
    total:usize,
    selected:Option<String>,
    detail:Option<Value>,
    include_trashed:bool,
    filter:String,
    search:Entity<QuickOpenInput>,
    pending:Option<(String,String,i64,String)>,
    status:String,
    tab:&'static str,
    editor:Option<AutomationEditor>,
    editor_locked:bool,
    manual_choice:Option<ManualRunChoice>,
}
impl AutomationsUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        let search=cx.new(|cx|QuickOpenInput::with_placeholder("Search automations",cx));
        cx.observe(&search,|_,_,cx|cx.notify()).detach();
        Self{open:false,busy:false,rows:Vec::new(),total:0,selected:None,detail:None,include_trashed:false,
            filter:String::new(),search,pending:None,status:String::new(),tab:"Overview",editor:None,editor_locked:false,manual_choice:None}
    }
}
impl Workbench{
    pub(super) fn open_automations(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.open{return;}
        self.automations_ui.open=true;self.automations_ui.pending=None;
        self.automations_ui.editor=None;self.automations_ui.editor_locked=false;self.automations_ui.manual_choice=None;
        self.refresh_automations(cx);
        let owner=cx.entity().downgrade();
        window.open_dialog(cx,move|dialog,_,cx|{
            let content=owner.upgrade().map(|entity|entity.update(cx,|view,cx|view.render_automations(cx)))
                .unwrap_or_else(||div().into_any_element());
            let close=owner.clone();
            dialog.title("Automations").w(px(880.)).centered().overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move|_,_,cx|{
                    let _=close.update(cx,|view,cx|{view.automations_ui.open=false;view.automations_ui.pending=None;view.automations_ui.editor=None;view.automations_ui.editor_locked=false;view.automations_ui.manual_choice=None;cx.notify();});
                    true
                }).child(content)
        });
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
        self.automations_ui.pending=None;
        self.run_automation_catalog("show",Some(id),None,cx);
    }
    fn run_automation_catalog(&mut self,op:&str,id:Option<String>,review:Option<Value>,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.automations_ui.status="Existing Runtime Host unavailable.".into();cx.notify();return;
        };
        let state=&mut self.automations_ui;
        state.busy=true;state.pending=None;
        state.status="Contacting Runtime Host…".into();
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
                    let detail=bridge.automations(&op,id.as_deref(),review.as_ref(),include).map(Some);
                    (op,detail,None)
                }
            }).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;
                state.busy=false;
                if let Some(list)=rows{
                    state.rows=list["items"].as_array().cloned().unwrap_or_default();
                    state.total=list["total"].as_u64().unwrap_or(0) as usize;
                }
                match result{
                    Ok(detail)=>{
                        if let Some(d)=detail.as_ref(){
                            let row=&d["automation"];
                            state.selected=row["id"].as_str().map(str::to_owned);
                            if let Some(existing)=state.rows.iter_mut().find(|r|r["id"]==row["id"]){*existing=row.clone();}
                        }else{state.selected=None;}
                        state.detail=detail;
                        if op=="trash"&&!state.include_trashed{
                            state.rows.retain(|r|r["state"]!="trashed");state.total=state.total.saturating_sub(1);state.selected=None;state.detail=None;
                        }
                        if op=="restore"&&state.filter=="trashed"{state.filter.clear();}
                        state.status=match op.as_str(){"pause"=>"Paused. Existing runs continue.","resume"=>"Approved schedule resumed.","approve"=>"Revision approved and schedule activated.","trash"=>"Moved to Trash.","restore"=>"Restored as draft.",_=>"Automation catalog loaded."}.into();
                    }
                    Err(_)=>{
                        state.detail=None;
                        if op=="list"{state.rows.clear();state.total=0;state.selected=None;}
                        state.status="Operation not confirmed. Refresh before retrying.".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn change_automation_state(&mut self,op:&str,cx:&mut Context<Self>){
        let state=&mut self.automations_ui;
        if !state.open||state.busy{return;}
        let Some(row)=state.detail.as_ref().map(|d|d["automation"].clone())else{return;};
        let eligible=match op{
            "approve"=>matches!(row["state"].as_str(),Some("draft"|"paused"|"blocked"))&&row["approved"]!=true&&row["circuitOpened"]!=true&&state.tab=="Review"&&state.detail.as_ref().is_some_and(|d|d["definition"].is_object()),
            "trash"=>matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked")),
            "restore"=>row["state"]=="trashed",
            "pause"=>row["state"]=="active",
            "resume"=>matches!(row["state"].as_str(),Some("paused"|"draft"))&&row["approved"]==true&&row["circuitOpened"]!=true,
            _=>false
        };
        if !eligible{return;}
        let (Some(id),Some(revision),Some(updated))=(row["id"].as_str(),row["revision"].as_i64(),row["updatedAt"].as_str())else{return;};
        let key=(op.to_owned(),id.to_owned(),revision,updated.to_owned());
        if state.pending.as_ref()!=Some(&key){
            state.pending=Some(key);
            state.status=match op{"pause"=>"Confirm pause: future scheduled runs stop; existing runs continue.","approve"=>"Confirm approval: the reviewed revision becomes active and can run automatically.","resume"=>"Confirm resume: the currently approved schedule can execute again.","trash"=>"Confirm move to Trash. This does not delete workspace files.","restore"=>"Confirm restore as draft. The schedule will not activate automatically.",_=>""}.into();
            cx.notify();return;
        }
        self.run_automation_catalog(op,Some(id.to_owned()),Some(row),cx);
    }

    fn begin_manual_run(&mut self,cx:&mut Context<Self>){
        let state=&mut self.automations_ui;
        if !state.open||state.busy||state.editor.is_some(){return;}
        let Some(detail)=state.detail.as_ref()else{return;};
        let row=&detail["automation"];
        if !detail["definition"].is_object()||!matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked"))||row["circuitOpened"]==true{return;}
        state.pending=None;
        state.manual_choice=Some(ManualRunChoice{
            review:row.clone(),precheck:true,overlap:"skip",
            mode:if row["state"]=="active"&&row["approved"]==true{"approved"}else{"draftTest"}
        });
        cx.notify();
    }
    fn submit_manual_run(&mut self,cx:&mut Context<Self>){
        let state=&mut self.automations_ui;
        if !state.open||state.busy{return;}
        let Some(choice)=state.manual_choice.as_ref()else{return;};
        let Some(detail)=state.detail.as_ref()else{return;};
        if detail["automation"]!=choice.review||!detail["definition"].is_object(){return;}
        let row=choice.review.clone();
        if choice.mode=="approved"&&(row["state"]!="active"||row["approved"]!=true){return;}
        let Some(id)=row["id"].as_str().map(str::to_owned)else{return;};
        let options=json!({"precheck":choice.precheck,"overlap":choice.overlap,"mode":choice.mode});
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            state.status="Existing Runtime Host unavailable.".into();cx.notify();return;
        };
        state.manual_choice=None;state.busy=true;state.status="Submitting the reviewed Run Now request…".into();cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.run_automation_now(&id,&row,&options)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;state.busy=false;
                match result{
                    Ok(detail)=>{
                        let row=&detail["automation"];
                        if let Some(existing)=state.rows.iter_mut().find(|r|r["id"]==row["id"]){*existing=row.clone();}
                        state.selected=row["id"].as_str().map(str::to_owned);
                        let number=detail["manualRun"]["number"].as_i64();
                        let status=detail["manualRun"]["status"].as_str();
                        state.status=match(number,status){
                            (Some(number),Some(status))=>format!("Run #{number} · Host reported {status}."),
                            _=>"Host returned no confirmed run; refresh history before retrying.".into()
                        };
                        state.detail=Some(detail);state.tab="Runs";
                    }
                    Err(_)=>{state.detail=None;state.status="Run outcome not confirmed. Refresh run history before retrying.".into();}
                }
                cx.notify();
            });
        }).detach();
    }
    fn render_manual_run(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.automations_ui;
        let choice=state.manual_choice.as_ref().expect("manual run choice");
        let row=&choice.review;
        let can_approved=row["state"]=="active"&&row["approved"]==true;
        let mut panel=div().flex().flex_col().gap_3()
            .child(div().text_sm().child(format!("Run Now · {} · Revision {}",row["name"].as_str().unwrap_or("Automation"),row["revision"])))
            .child(div().text_xs().text_color(rgb(MUTED)).child("One manual run. Review its exact prompt, target and policies below. Draft test and exact-revision approval do not activate the schedule."))
            .child(native_components::compact_action("run-precheck",if choice.precheck{"Run Precheck ✓"}else{"Skip Precheck"},!state.busy)
                .on_click(cx.listener(|view,_,_,cx|{if let Some(c)=view.automations_ui.manual_choice.as_mut(){c.precheck=!c.precheck;cx.notify();}})))
            .child(div().text_sm().child("Run mode"))
            .child(div().flex().flex_wrap().gap_1().children([("approved","Approved Schedule"),("draftTest","Audited Draft Test"),("exactRevision","Approve Exact Revision for This Run")].into_iter().map(|(mode,label)|{
                native_components::compact_action(format!("run-mode-{mode}"),if choice.mode==mode{format!("{label} ✓")}else{label.to_owned()},!state.busy&&(mode!="approved"||can_approved))
                    .on_click(cx.listener(move|view,_,_,cx|{if let Some(c)=view.automations_ui.manual_choice.as_mut(){c.mode=mode;cx.notify();}}))
            })))
            .child(div().text_sm().child("If another run is active"))
            .child(div().flex().flex_wrap().gap_1().children([("skip","Skip"),("queue","Queue"),("runLatestOnce","Run Latest Once"),("forceParallel","Force Parallel")].into_iter().map(|(overlap,label)|{
                native_components::compact_action(format!("run-overlap-{overlap}"),if choice.overlap==overlap{format!("{label} ✓")}else{label.to_owned()},!state.busy)
                    .on_click(cx.listener(move|view,_,_,cx|{if let Some(c)=view.automations_ui.manual_choice.as_mut(){c.overlap=overlap;cx.notify();}}))
            })));
        if choice.overlap=="forceParallel"{panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Force Parallel allows another run to execute concurrently."));}
        if let Some(d)=state.detail.as_ref(){
            let document=serde_json::to_string_pretty(&d["definition"]).unwrap_or_default();
            panel=panel.child(div().id("run-review-scroll").max_h(px(310.)).overflow_y_scroll().text_xs().child(document));
        }
        panel.child(div().flex().gap_2()
            .child(native_components::compact_action("run-confirm","Confirm Run",!state.busy&&(choice.mode!="approved"||can_approved))
                .on_click(cx.listener(|view,_,_,cx|view.submit_manual_run(cx))))
            .child(native_components::compact_action("run-cancel","Cancel",!state.busy)
                .on_click(cx.listener(|view,_,_,cx|{view.automations_ui.manual_choice=None;cx.notify();}))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone())).into_any_element()
    }

    fn render_automations(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.automations_ui;
        if state.editor.is_some(){return self.render_automation_editor(cx);}
        if state.manual_choice.is_some(){return self.render_manual_run(cx);}
        let q=state.search.read(cx).query().trim().to_lowercase();
        let mut list=div().flex().flex_col().gap_2().w(px(270.)).flex_shrink_0()
             .child(native_components::compact_action("automation-new","New Automation",!state.busy)
                .on_click(cx.listener(|view,_,_,cx|view.begin_automation_editor(false,cx))))
            .child(state.search.clone())
            .child(div().flex().flex_wrap().gap_1().children(["","active","paused","draft","blocked","archived","trashed"].into_iter().map(|filter|{
                let label=if filter.is_empty(){"All"}else{filter};
                native_components::compact_action(format!("automation-filter-{filter}"),if state.filter==filter{format!("{label} ✓")}else{label.to_owned()},!state.busy)
                    .on_click(cx.listener(move|view,_,_,cx|{view.automations_ui.filter=filter.into();view.automations_ui.pending=None;cx.notify();}))
            })))
            .child(native_components::compact_action("automation-trash-filter",if state.include_trashed{"Hide Trash"}else{"Include Trash"},!state.busy)
                .on_click(cx.listener(|view,_,_,cx|{view.automations_ui.include_trashed=!view.automations_ui.include_trashed;view.refresh_automations(cx);})));
        let mut items=div().id("automation-catalog-scroll").flex().flex_col().gap_1().max_h(px(380.)).overflow_y_scroll();
        let mut visible=0;
        for row in &state.rows{
            let name=row["name"].as_str().unwrap_or("Automation");
            if (!state.filter.is_empty()&&row["state"]!=state.filter)||(!q.is_empty()&&!format!("{name} {}",row["description"].as_str().unwrap_or("")).to_lowercase().contains(&q)){continue;}
            let Some(id)=row["id"].as_str().map(str::to_owned)else{continue;};
            visible+=1;
            let label=format!("{}{} · {}",if state.selected.as_deref()==Some(id.as_str()){"✓ "}else{""},name,row["state"].as_str().unwrap_or("?"));
            items=items.child(native_components::compact_action(format!("automation-item-{id}"),label,!state.busy)
                .on_click(cx.listener(move|view,_,_,cx|view.select_automation(id.clone(),cx))));
        }
        if visible==0{items=items.child(div().text_xs().text_color(rgb(MUTED)).child("No matching automations."));}
        list=list.child(div().text_xs().text_color(rgb(MUTED)).child(format!("{visible} visible · {} total · first 200 loaded",state.total))).child(items);
        let mut detail=div().flex_1().min_w_0().flex().flex_col().gap_2();
        if let Some(d)=state.detail.as_ref(){
            let row=&d["automation"];
            detail=detail.child(div().text_sm().child(row["name"].as_str().unwrap_or("Automation").to_owned()))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} · Revision {} · {}",row["state"].as_str().unwrap_or("?"),row["revision"],if row["approved"]==true{"Approved"}else{"Not approved"})))
                .child(div().flex().flex_wrap().gap_1()
                    .child(native_components::compact_action("automation-edit","Edit",!state.busy&&d["definition"].is_object()&&!matches!(row["state"].as_str(),Some("archived"|"trashed")))
                        .on_click(cx.listener(|view,_,_,cx|view.begin_automation_editor(true,cx))))
                    .child(native_components::compact_action("automation-clone","Clone",!state.busy&&d["definition"].is_object())
                        .on_click(cx.listener(|view,_,_,cx|view.clone_automation_editor(cx))))
                    .child(native_components::compact_action("automation-run-now","Run Now",!state.busy&&d["definition"].is_object()&&matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked"))&&row["circuitOpened"]!=true)
                        .on_click(cx.listener(|view,_,_,cx|view.begin_manual_run(cx))))
                    .child(native_components::compact_action("automation-trash",if state.pending.as_ref().is_some_and(|k|k.0=="trash"){"Confirm Trash"}else{"Trash"},!state.busy&&matches!(row["state"].as_str(),Some("draft"|"active"|"paused"|"blocked")))
                        .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("trash",cx))))
                    .child(native_components::compact_action("automation-restore",if state.pending.as_ref().is_some_and(|k|k.0=="restore"){"Confirm Restore"}else{"Restore"},!state.busy&&row["state"]=="trashed")
                        .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("restore",cx))))
                    .child(native_components::compact_action("automation-review","Review Revision",!state.busy&&d["definition"].is_object())
                        .on_click(cx.listener(|view,_,_,cx|{view.automations_ui.tab="Review";view.automations_ui.pending=None;cx.notify();})))
                    .child(native_components::compact_action("automation-pause",if state.pending.as_ref().is_some_and(|k|k.0=="pause"){"Confirm Pause"}else{"Pause"},!state.busy&&row["state"]=="active")
                        .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("pause",cx))))
                    .child(native_components::compact_action("automation-resume",if state.pending.as_ref().is_some_and(|k|k.0=="resume"){"Confirm Resume"}else{"Resume"},!state.busy&&matches!(row["state"].as_str(),Some("paused"|"draft"))&&row["approved"]==true&&row["circuitOpened"]!=true)
                        .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("resume",cx))))
                    .when(state.pending.is_some(),|p|p.child(native_components::compact_action("automation-cancel-confirm","Cancel",true).on_click(cx.listener(|view,_,_,cx|{view.automations_ui.pending=None;cx.notify();})))))
                .child(div().flex().gap_1().children(["Overview","Runs","Audit","Review"].into_iter().map(|tab|{
                    native_components::compact_action(format!("automation-tab-{tab}"),if state.tab==tab{format!("{tab} ✓")}else{tab.to_owned()},true)
                        .on_click(cx.listener(move|view,_,_,cx|{view.automations_ui.tab=tab;view.automations_ui.pending=None;cx.notify();}))
                })));
            let mut content=div().id("automation-detail-scroll").flex().flex_col().gap_2().max_h(px(360.)).overflow_y_scroll();
            match state.tab{
                "Review"=>{
                    if d["definition"].is_object(){
                        let definition=serde_json::to_string_pretty(&d["definition"]).unwrap_or_default();
                        content=content.child(div().text_sm().child("Review the exact saved configuration, including prompt, target, schedule and policies."))
                            .child(div().text_xs().child(definition));
                    }else{content=content.child(div().text_xs().child("Complete definition unavailable. Approval is disabled."));}
                },
                "Runs"=>for run in d["runs"].as_array().into_iter().flatten(){
                    content=content.child(div().border_b_1().border_color(rgb(BORDER)).p_2().flex().flex_col().gap_1()
                        .child(div().text_sm().child(format!("#{} · {} · {}",run["number"],run["status"].as_str().unwrap_or("?"),run["trigger"].as_str().unwrap_or("?"))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(run["scheduledAt"].as_str().unwrap_or("").to_owned()))
                        .child(div().text_xs().child(run["summary"].as_str().or_else(||run["error"].as_str()).unwrap_or("").to_owned())));
                },
                "Audit"=>for event in d["audit"].as_array().into_iter().flatten(){
                    content=content.child(div().border_b_1().border_color(rgb(BORDER)).p_2().text_xs()
                        .child(format!("{} · {} · {}",event["action"].as_str().unwrap_or("?"),event["actorKind"].as_str().unwrap_or("?"),event["createdAt"].as_str().unwrap_or(""))));
                },
                _=>{
                    content=content.child(div().text_xs().child(row["description"].as_str().unwrap_or("").to_owned()))
                        .child(div().text_sm().child(format!("{} · {}",row["scheduleKind"].as_str().unwrap_or("?"),row["targetKind"].as_str().unwrap_or("?"))))
                        .child(div().text_sm().child("Upcoming occurrences"));
                    for item in d["occurrences"].as_array().into_iter().flatten(){
                        content=content.child(div().text_xs().text_color(rgb(MUTED)).child(item["localTime"].as_str().unwrap_or("").to_owned()));
                    }
                    content=content.child(div().text_sm().child(if d["promptTruncated"]==true{"Prompt (first 8192 characters)"}else{"Prompt"}))
                        .child(div().text_xs().child(d["prompt"].as_str().unwrap_or("").to_owned()));
                }
            }
            detail=detail.child(content);
            if state.tab=="Review"{
                let eligible=d["definition"].is_object()&&matches!(row["state"].as_str(),Some("draft"|"paused"|"blocked"))&&row["approved"]!=true&&row["circuitOpened"]!=true;
                detail=detail.child(native_components::compact_action("automation-approve",if state.pending.as_ref().is_some_and(|k|k.0=="approve"){"Confirm Approval and Activate"}else{"Approve Revision and Activate"},!state.busy&&eligible)
                    .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("approve",cx))));
            }
        }else{detail=detail.child(div().text_xs().text_color(rgb(MUTED)).child("Select an automation to review its schedule and run history."));}
        div().flex().flex_col().gap_3().child(div().flex().items_center().gap_2()
            .child(div().flex_1().text_sm().child("Classic Runtime Host automations"))
            .child(native_components::compact_action("automation-refresh","Refresh",!state.busy)
                .on_click(cx.listener(|view,_,_,cx|view.refresh_automations(cx)))))
            .child(div().flex().gap_3().child(list).child(detail))
            .child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone())).into_any_element()
    }
}
