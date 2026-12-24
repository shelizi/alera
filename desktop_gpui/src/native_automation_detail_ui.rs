//! One automation: actions, overview, run history and audit trail.
use super::*;
use super::catalog_ui::{loading,state_label};
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui_kit::component::scroll::ScrollableElement as _;

const INFO_LABEL_WIDTH:f32=100.0;

fn panel()->gpui::Div{
    div().w_full().px(px(12.0)).py(px(6.0)).rounded(px(10.0)).border_1().border_color(rgb(BORDER)).bg(rgb(PANEL)).flex().flex_col()
}
fn info_row(label:String,value:String)->gpui::Div{
    div().py(px(6.0)).flex().items_start()
        .child(div().w(px(INFO_LABEL_WIDTH)).flex_shrink_0().text_xs().text_color(rgb(MUTED)).child(label))
        .child(div().flex_1().min_w_0().text_sm().line_clamp(4).child(value))
}
fn heading(label:String)->gpui::Div{div().text_sm().font_weight(gpui::FontWeight::MEDIUM).child(label)}
fn note(text:String)->gpui::Div{div().text_sm().text_color(rgb(MUTED)).child(text)}
fn event_row(leading:Option<gpui::Div>,title:String,subtitle:String)->gpui::Div{
    div().w_full().py(px(6.0)).flex().items_center().gap(px(12.0)).children(leading)
        .child(div().flex_1().min_w_0().flex().flex_col()
            .child(div().text_sm().child(title))
            .child(div().text_xs().text_color(rgb(MUTED)).line_clamp(3).child(subtitle)))
}

/// The value under the one variant key of an externally tagged Host enum.
fn variant(value:&Value)->&Value{
    value.as_object().and_then(|map|map.values().next()).unwrap_or(&Value::Null)
}

fn run_status(status:&str)->(&str,UiIcon,u32){
    match status{
        "success"=>("Success",UiIcon::Success,AGENT_DONE),
        "failure"=>("Failure",UiIcon::Error,AGENT_BLOCKED),
        "timeout"=>("Timeout",UiIcon::Error,AGENT_BLOCKED),
        "blocked"=>("Blocked",UiIcon::Blocked,AGENT_WAITING),
        "cancelled"=>("Cancelled",UiIcon::Blocked,AGENT_WAITING),
        "pending"=>("Pending",UiIcon::Loading,AGENT_WORKING),
        "dispatching"=>("Dispatching",UiIcon::Loading,AGENT_WORKING),
        "dispatched"=>("Dispatched",UiIcon::Loading,AGENT_WORKING),
        "waitingForUser"=>("Waiting For User",UiIcon::Loading,AGENT_WORKING),
        "precheckSkipped"=>("Skipped By Precheck",UiIcon::Loading,AGENT_WORKING),
        "misfireSkipped"=>("Skipped After Misfire",UiIcon::Loading,AGENT_WORKING),
        "overlapSkipped"=>("Skipped By Overlap",UiIcon::Loading,AGENT_WORKING),
        "queueLimitSkipped"=>("Skipped By Queue Limit",UiIcon::Loading,AGENT_WORKING),
        other=>(other,UiIcon::Loading,AGENT_WORKING),
    }
}

/// Classic's compact policy and limit lines, with localized words.
fn policy_lines(locale:UiLocale,definition:&Value)->(String,String){
    let word=|key:&str,fallback:&str|tr(locale,super::editor_ui::choice_label(definition[key].as_str().unwrap_or(fallback)));
    let number=|key:&str|definition[key].as_i64().map_or_else(||"-".to_owned(),|n|n.to_string());
    (
        format!("{} {} · {} {} · {} {} · {} {}",tr(locale,"Setup"),word("setupPolicy","wait"),tr(locale,"Overlap"),word("overlapPolicy","skip"),
            tr(locale,"Misfire"),word("misfirePolicy","skip"),tr(locale,"Cleanup"),word("cleanupPolicy","preserve")),
        format!("{} {} · {} {}s · {} {}s · {} {}",tr(locale,"Queue"),number("queueCap"),tr(locale,"Inactivity"),number("inactivityTimeoutSeconds"),
            tr(locale,"Heartbeat"),number("heartbeatIntervalSeconds"),tr(locale,"Retries"),number("retryMaxAttempts")),
    )
}

impl Workbench{
    pub(super) fn render_automation_detail(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let content=match state.detail.as_ref(){
            Some(detail)=>self.render_automation_detail_content(detail,cx),
            None if state.busy=>loading().into_any_element(),
            None if state.selected.is_some()=>empty_state(UiIcon::Error,tr(locale,"Automation unavailable"),tr(locale,"Its details could not be confirmed with the Runtime Host."),
                Some(native_components::action_button("automation-detail-retry",tr(locale,"Retry"),true,false)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_automations(cx))).into_any_element())).into_any_element(),
            None=>empty_state(UiIcon::Checks,tr(locale,"Select an automation"),tr(locale,"Choose an automation to inspect its schedule, target, and runs."),None).into_any_element(),
        };
        div().size_full().pl(px(12.0)).child(content).into_any_element()
    }
    fn render_automation_detail_content(&self,detail:&Value,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let row=&detail["automation"];
        let can=|op:&str|!state.busy&&automation_change_allowed(detail,op);
        let labelled_icon=|kind:UiIcon,label:&str,enabled:bool|div().flex().items_center().gap(px(6.0))
            .child(icon(kind,16.0,if enabled{TEXT}else{MUTED})).child(tr(locale,label));
        let mut actions=div().flex().flex_wrap().gap_2();
        if row["approved"]!=true&&row["state"]!="trashed"{
            let enabled=can("approve");
            actions=actions.child(Button::new("automation-approve").primary().disabled(!enabled).child(labelled_icon(UiIcon::Secure,"Approve",enabled))
                .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("approve",cx))));
        }
        let enabled=can("runNow");
        actions=actions.child(Button::new("automation-run-now").primary().disabled(!enabled).child(labelled_icon(UiIcon::Bot,"Run Now",enabled))
            .on_click(cx.listener(|view,_,window,cx|view.begin_manual_run(window,cx))));
        actions=if row["state"]=="active"{
            actions.child(native_components::action_button("automation-pause",tr(locale,"Pause"),false,false).disabled(!can("pause"))
                .on_click(cx.listener(|view,_,window,cx|view.begin_automation_pause(window,cx))))
        }else{
            actions.child(native_components::action_button("automation-resume",tr(locale,"Resume"),false,false).disabled(!can("resume"))
                .on_click(cx.listener(|view,_,_,cx|view.change_automation_state("resume",cx))))
        };
        let (op,label)=if row["state"]=="trashed"{("restore","Restore")}else{("trash","Trash")};
        actions=actions.child(Button::new("automation-trash").ghost().label(tr(locale,label)).disabled(!can(op))
            .on_click(cx.listener(move|view,_,_,cx|view.change_automation_state(op,cx))));

        let tabs=div().w_full().flex().border_b_1().border_color(rgb(BORDER)).children(["Overview","Runs","Audit"].map(|tab|{
            let selected=state.tab==tab;
            div().flex_1().flex().flex_col()
                .child(Button::new(gpui::SharedString::from(format!("automation-tab-{tab}"))).ghost().w_full().label(tr(locale,tab)).selected(selected)
                    .on_click(cx.listener(move|view,_,_,cx|{view.automations_ui.tab=tab;cx.notify();})))
                .child(div().h(px(2.0)).w_full().when(selected,|line|line.bg(rgb(alera_gpui_desktop::visual_tokens::ACCENT))))
        }));
        let body=match state.tab{
            "Runs"=>self.render_automation_runs(detail,cx),
            "Audit"=>render_audit(locale,detail),
            _=>self.render_automation_overview(detail),
        };
        div().size_full().flex().flex_col().gap(px(12.0))
            .child(div().flex().items_center().gap(px(4.0))
                .child(div().flex_1().min_w_0().truncate().font_weight(gpui::FontWeight::MEDIUM).child(row["name"].as_str().unwrap_or_default().to_owned()))
                .child(div().mr_1().text_xs().child(tr(locale,state_label(row["state"].as_str().unwrap_or_default()))))
                .child(icon_button("automation-refresh",UiIcon::Refresh,tr(locale,"Refresh"),false).disabled(state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_automations(cx))))
                .child(icon_button("automation-edit",UiIcon::Edit,tr(locale,"Edit"),false).disabled(!can("edit"))
                    .on_click(cx.listener(|view,_,window,cx|view.begin_automation_editor(true,window,cx))))
                .child(icon_button("automation-clone",UiIcon::Copy,tr(locale,"Clone"),false).disabled(state.busy||!detail["definition"].is_object())
                    .on_click(cx.listener(|view,_,window,cx|view.clone_automation_editor(window,cx)))))
            .child(actions)
            .child(tabs)
            // One scroll position per automation and tab, as Classic keeps it.
            .child(div().id(gpui::SharedString::from(format!("automation-body-{}-{}",state.tab,row["id"].as_str().unwrap_or_default())))
                .flex_1().min_h_0().child(div().size_full().overflow_y_scrollbar().child(body)))
            .into_any_element()
    }
    fn render_automation_overview(&self,detail:&Value)->gpui::Div{
        let locale=self.settings_menu_locale;
        let row=&detail["automation"];
        let definition=&detail["definition"];
        let text=|value:&Value|value.as_str().filter(|text|!text.is_empty()).map(str::to_owned);
        let not_set=||tr(locale,"Not set");
        let label=|text:&str|tr(locale,text);
        let mut info=panel().child(info_row(label("Slug"),text(&row["slug"]).unwrap_or_else(not_set)));
        if definition.is_object(){
            let schedule=variant(&definition["schedule"]);
            let target=variant(&definition["target"]);
            let workspace=text(&target["workspace_id"]).or_else(||text(&target["source_workspace_id"]));
            let (policies,limits)=policy_lines(locale,definition);
            info=info
                .child(info_row(label("Schedule"),format!("{} · {}",tr(locale,row["scheduleKind"].as_str().unwrap_or_default()),text(&schedule["timezone"]).unwrap_or_else(||"UTC".into()))))
                .child(info_row(label("Cron / time"),text(&schedule["cron"]).or_else(||text(&schedule["at"])).unwrap_or_else(not_set)))
                .child(info_row(label("Target"),format!("{} · {}",tr(locale,match row["targetKind"].as_str().unwrap_or_default(){
                    "Existing tab"=>"Existing Tab","Fresh tab"=>"Fresh Tab",_=>"Managed Workspace"}),
                    workspace.map_or_else(not_set,|id|self.automation_reference_name("Workspace",&id)))))
                .child(info_row(label("Policies"),policies))
                .child(info_row(label("Limits"),limits));
        }
        if let Some(project)=text(&row["projectId"]){info=info.child(info_row(label("Project"),self.automation_reference_name("Project",&project)));}
        let tags=row["tagIds"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|id|self.automation_reference_name("Tag",id)).collect::<Vec<_>>();
        if !tags.is_empty(){info=info.child(info_row(label("Tags"),tags.join(", ")));}
        info=info.child(info_row(label("Revision"),format!("{} · {}",row["revision"],tr(locale,if row["approved"]==true{"approved"}else{"draft changes"}))));
        if let Some(description)=text(&row["description"]){info=info.child(info_row(label("Description"),description));}
        let prompt=text(&definition["promptTemplate"]).or_else(||text(&detail["prompt"])).unwrap_or_default();
        info=info.child(info_row(label("Prompt"),prompt.clone()));
        if definition.is_object(){info=info.child(info_row(label("Prompt Preview"),prompt_preview(locale,definition,row["id"].as_str().unwrap_or_default())));}

        let policy=&detail["effectivePolicies"];
        let answer=|value:&Value|tr(locale,match value.as_bool(){Some(true)=>"Yes",Some(false)=>"No",None=>"Not set"});
        let mut policies=panel();
        if let Some(id)=text(&policy["targetProfileId"]){policies=policies.child(info_row(label("Agent Profile"),self.automation_reference_name("Profile",&id)));}
        for (name,value) in [
            ("May Activate Or Edit Active Automations",&policy["targetProfile"]["mayActivateOrEditActive"]),
            ("May Execute Automations",&policy["targetProfile"]["mayExecute"]),
            ("Repository Declares Automations",&policy["project"]["repoDeclared"]),
            ("Require Local Approval",&policy["project"]["restrictive"]),
            ("Local Approval Granted",&policy["project"]["localApproved"]),
        ]{
            policies=policies.child(div().py(px(6.0)).flex().items_center().gap_3()
                .child(div().flex_1().min_w_0().text_xs().text_color(rgb(MUTED)).child(tr(locale,name))).child(div().text_sm().child(answer(value))));
        }

        let mut timeline=div().flex().flex_col();
        let mut events=0;
        for run in detail["runs"].as_array().into_iter().flatten().filter(|run|run["status"].as_str().is_some_and(|s|ACTIVE_RUN.contains(&s))){
            events+=1;
            timeline=timeline.child(event_row(Some(icon(UiIcon::Loading,20.0,AGENT_WORKING)),format!("{} #{}",label("Active Run"),run["number"]),
                tr(locale,run_status(run["status"].as_str().unwrap_or_default()).0)));
        }
        for occurrence in detail["occurrences"].as_array().into_iter().flatten().take(5){
            events+=1;
            timeline=timeline.child(event_row(Some(icon(UiIcon::Checks,20.0,MUTED)),
                text(&occurrence["localTime"]).or_else(||text(&occurrence["scheduledAt"])).unwrap_or_default(),label("Scheduled occurrence")));
        }
        if events==0{timeline=timeline.child(note(label("No active run or upcoming occurrence.")));}
        div().pr(px(12.0)).pb_2().flex().flex_col().gap(px(12.0)).child(info)
            .child(heading(label("Prompt Preview"))).child(div().text_sm().child(prompt))
            .child(heading(label("Effective Policy"))).child(policies)
            .child(heading(label("Signature Timeline"))).child(timeline)
    }
    fn render_automation_runs(&self,detail:&Value,cx:&mut Context<Self>)->gpui::Div{
        let locale=self.settings_menu_locale;
        let runs=detail["runs"].as_array().map(Vec::as_slice).unwrap_or_default();
        let mut list=div().pr(px(12.0)).flex().flex_col();
        if runs.is_empty(){return list.child(note(tr(locale,"No runs yet.")));}
        for run in runs{
            let status=run["status"].as_str().unwrap_or_default();
            let (label,glyph,color)=run_status(status);
            let subtitle=if run["cancelRequested"]==true{tr(locale,"Cancellation requested")}else{
                ["summary","error","trigger"].iter().find_map(|key|run[*key].as_str().filter(|text|!text.is_empty())).unwrap_or_default().to_owned()};
            let mut line=event_row(Some(icon(glyph,16.0,color)),format!("#{} · {}",run["number"],tr(locale,label)),subtitle);
            let enabled=!self.automations_ui.busy&&run["controlToken"].is_string()&&run["cancelRequested"]!=true;
            let operations:&[(&'static str,&str)]=if status=="waitingForUser"{&[("resumeWaiting","Resume"),("extendWaiting","Extend"),("cancelRun","Cancel")]}
                else if ACTIVE_RUN.contains(&status){&[("cancelRun","Cancel")]}else{&[]};
            for (op,label) in operations.iter().copied(){
                let review=run.clone();
                line=line.child(native_components::compact_action(format!("automation-{op}-{}",run["id"].as_str().unwrap_or_default()),tr(locale,label),enabled)
                    .on_click(cx.listener(move|view,_,_,cx|view.change_automation_run(op,&review,cx))));
            }
            list=list.child(line);
        }
        list
    }
}

fn render_audit(locale:UiLocale,detail:&Value)->gpui::Div{
    let events=detail["audit"].as_array().map(Vec::as_slice).unwrap_or_default();
    let list=div().pr(px(12.0)).flex().flex_col();
    if events.is_empty(){return list.child(note(tr(locale,"No audit events yet.")));}
    list.children(events.iter().map(|event|event_row(None,event["action"].as_str().unwrap_or_default().to_owned(),
        format!("{} · {}",event["createdAt"].as_str().unwrap_or_default(),event["actorKind"].as_str().unwrap_or_default()))))
}
