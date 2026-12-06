//! Automation editor uses the existing Host definition vocabulary, including
//! the runtime's externally tagged schedule and target enum fields.
use super::*;
use serde_json::{json,Value};
use std::collections::BTreeMap;

const GENERAL:[(&str,&str,bool);6]=[
    ("name","Name",false),("slug","Slug",false),("description","Description",true),
    ("projectId","Project ID (optional)",false),("tagIds","Tag IDs (comma-separated)",false),("promptTemplate","Prompt template",true)
];
const SCHEDULE:[(&str,&str,bool);6]=[
    ("timezone","IANA timezone",false),("cron","Cron expression",false),("at","Execution time (RFC3339)",false),
    ("start_at","Start time (optional, RFC3339)",false),("end_at","End time (optional, RFC3339)",false),
    ("max_scheduled_runs","Maximum scheduled runs (optional)",false)
];
const TARGET:[(&str,&str,bool);6]=[
    ("workspace_id","Workspace ID",false),("tab_id","Tab ID",false),("conversation_id","Conversation ID",false),
    ("agent_profile_id","Agent profile ID",false),("source_branch","Source branch",false),("name_template","Workspace name template",false)
];
const ADVANCED_KEYS:&[&str]=&["setupPolicy","cleanupPolicy","overlapPolicy","queueCap","inactivityTimeoutSeconds","heartbeatIntervalSeconds",
    "misfireGraceSeconds","misfirePolicy","retryMaxAttempts","retryBackoffSeconds","circuitFailureThreshold","circuitOpenSeconds","precheck","notifyOnSuccess"];

pub(super) struct AutomationEditor{
    pub(super) review:Option<Value>,
    fields:BTreeMap<&'static str,Entity<QuickOpenInput>>,
    schedule:&'static str,
    target:&'static str,
    advanced:Entity<QuickOpenInput>,
    error:String,
}
impl AutomationEditor{
    pub(super) fn new(review:Option<Value>,document:Option<&Value>,cx:&mut Context<Workbench>)->Option<Self>{
        let doc=document.cloned().unwrap_or_else(||json!({"name":"","slug":"","description":"","projectId":null,"tagIds":[],"promptTemplate":"",
            "schedule":{"recurring":{"cron":"0 9 * * 1-5","timezone":"UTC"}},"target":{"freshTab":{"workspace_id":"","agent_profile_id":""}}}));
        let schedule=if doc["schedule"].get("oneTime").is_some(){"oneTime"}else{"recurring"};
        let target=if doc["target"].get("existingTab").is_some(){"existingTab"}else if doc["target"].get("managedWorkspace").is_some(){"managedWorkspace"}else{"freshTab"};
        let schedule_doc=&doc["schedule"][schedule];
        let target_doc=&doc["target"][target];
        fn field_value(v:&Value)->String{match v{Value::String(s)=>s.clone(),Value::Null=>String::new(),Value::Number(n)=>n.to_string(),_=>String::new()}}
        let mut fields=BTreeMap::new();
        for (key,label,multi) in GENERAL.into_iter().chain(SCHEDULE).chain(TARGET){
            let value=match key{
                "tagIds"=>doc[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                "workspace_id"=>field_value(&target_doc[if target=="managedWorkspace"{"source_workspace_id"}else{"workspace_id"}]),
                "name_template"=>target_doc[key].as_str().unwrap_or("auto-{{automation.slug}}-{{run.number}}").to_owned(),
                "source_branch"=>target_doc[key].as_str().unwrap_or("main").to_owned(),
                "at"=>schedule_doc[key].as_str().unwrap_or("").to_owned(),
                "cron"=>schedule_doc[key].as_str().unwrap_or("0 9 * * 1-5").to_owned(),
                _ if SCHEDULE.iter().any(|(k,_,_)|*k==key)=>field_value(&schedule_doc[key]),
                _ if TARGET.iter().any(|(k,_,_)|*k==key)=>field_value(&target_doc[key]),
                _=>field_value(&doc[key]),
            };
            let input=cx.new(|cx|QuickOpenInput::automation_input(label,multi,cx));
            if !input.update(cx,|i,cx|i.set_query(&value,cx)){return None;}
            cx.observe(&input,|_,_,cx|cx.notify()).detach();
            fields.insert(key,input);
        }
        let mut advanced=serde_json::Map::new();
        for key in ADVANCED_KEYS{
            if let Some(value)=doc.get(*key){advanced.insert((*key).into(),value.clone());}
        }
        if document.is_none(){
            advanced.extend(json!({"setupPolicy":"wait","cleanupPolicy":null,"overlapPolicy":"skip","queueCap":10,
                "inactivityTimeoutSeconds":7200,"heartbeatIntervalSeconds":60,"misfireGraceSeconds":900,
                "misfirePolicy":"skip","retryMaxAttempts":3,"retryBackoffSeconds":60,"circuitFailureThreshold":3,
                "circuitOpenSeconds":900,"precheck":null,"notifyOnSuccess":false}).as_object()?.clone());
        }
        let advanced_text=serde_json::to_string_pretty(&advanced).ok()?;
        let advanced=cx.new(|cx|QuickOpenInput::automation_input("Advanced policies (JSON)",true,cx));
        if !advanced.update(cx,|i,cx|i.set_query(&advanced_text,cx)){return None;}
        cx.observe(&advanced,|_,_,cx|cx.notify()).detach();
        Some(Self{review,fields,schedule,target,advanced,error:String::new()})
    }
    fn visible(&self,key:&str)->bool{
        match key{
            "cron"|"start_at"|"end_at"|"max_scheduled_runs"=>self.schedule=="recurring",
            "at"=>self.schedule=="oneTime",
            "tab_id"|"conversation_id"=>self.target=="existingTab",
            "agent_profile_id"=>self.target!="existingTab",
            "source_branch"|"name_template"=>self.target=="managedWorkspace",
            _=>true,
        }
    }
    fn draft(&self,cx:&App)->Result<Value,String>{
        let text=|key:&str|self.fields.get(key).map(|f|f.read(cx).query().trim().to_owned()).unwrap_or_default();
        let required=|key:&str|{let s=text(key);if s.is_empty(){Err(format!("{key} is required."))}else{Ok(s)}};
        let optional=|key:&str|{let s=text(key);if s.is_empty(){Value::Null}else{json!(s)}};
        let mut result=serde_json::Map::new();
        let advanced:Value=serde_json::from_str(self.advanced.read(cx).query()).map_err(|_|"Advanced policies must be a JSON object.".to_owned())?;
        let advanced=advanced.as_object().ok_or_else(||"Advanced policies must be a JSON object.".to_owned())?;
        if advanced.keys().any(|k|!ADVANCED_KEYS.contains(&k.as_str())){return Err("Unknown advanced policy field.".into());}
        result.extend(advanced.clone());
        for key in ["name","slug","promptTemplate"]{result.insert(key.into(),json!(required(key)?));}
        result.insert("description".into(),json!(text("description")));
        result.insert("projectId".into(),optional("projectId"));
        result.insert("tagIds".into(),json!(text("tagIds").split(',').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>()));
        let timezone=required("timezone")?;
        let schedule=if self.schedule=="oneTime"{
            json!({"oneTime":{"at":required("at")?,"timezone":timezone}})
        }else{
            let mut v=json!({"cron":required("cron")?,"timezone":timezone});
            for key in ["start_at","end_at"]{v[key]=optional(key);}
            let limit=text("max_scheduled_runs");
            v["max_scheduled_runs"]=if limit.is_empty(){Value::Null}else{json!(limit.parse::<i64>().ok().filter(|n|*n>0).ok_or_else(||"Maximum runs must be positive.".to_owned())?)};
            json!({"recurring":v})
        };
        let workspace=required("workspace_id")?;
        let target=match self.target{
            "existingTab"=>json!({"existingTab":{"workspace_id":workspace,"tab_id":required("tab_id")?,"conversation_id":required("conversation_id")?}}),
            "managedWorkspace"=>json!({"managedWorkspace":{"source_workspace_id":workspace,"source_branch":required("source_branch")?,"name_template":required("name_template")?,"agent_profile_id":required("agent_profile_id")?}}),
            _=>json!({"freshTab":{"workspace_id":workspace,"agent_profile_id":required("agent_profile_id")?}}),
        };
        result.insert("schedule".into(),schedule);result.insert("target".into(),target);
        Ok(Value::Object(result))
    }
}

impl Workbench{
    pub(super) fn clone_automation_editor(&mut self,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let Some(d)=self.automations_ui.detail.as_ref()else{return;};
        if !d["definition"].is_object(){return;}
        let mut document=d["definition"].clone();
        let name=document["name"].as_str().unwrap_or("Automation").to_owned();
        let slug=document["slug"].as_str().unwrap_or("automation").to_owned();
        document["name"]=json!(format!("{name} Copy"));
        document["slug"]=json!(format!("{slug}-copy"));
        let editor=AutomationEditor::new(None,Some(&document),cx);
        if editor.is_some(){
            self.automations_ui.pending=None;
            self.automations_ui.editor_locked=false;
            self.automations_ui.editor=editor;
            self.automations_ui.status="Review and save the copy as a new draft. The original task is unchanged.".into();
        }else{self.automations_ui.status="The definition cannot be loaded into the editor.".into();}
        cx.notify();
    }
    pub(super) fn begin_automation_editor(&mut self,editing:bool,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let (review,document)=if editing{
            let Some(d)=self.automations_ui.detail.as_ref()else{return;};
            if !d["definition"].is_object()||matches!(d["automation"]["state"].as_str(),Some("archived"|"trashed")){return;}
            (Some(d["automation"].clone()),Some(d["definition"].clone()))
        }else{(None,None)};
        let editor=AutomationEditor::new(review,document.as_ref(),cx);
        if editor.is_none(){
            self.automations_ui.status="Definition exceeds editor limits or cannot be loaded safely.".into();
        }else{
            self.automations_ui.pending=None;
            self.automations_ui.status="Save does not automatically approve a new or materially changed definition.".into();
            self.automations_ui.editor=editor;
        }
        cx.notify();
    }
    pub(super) fn save_automation_editor(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if !self.automations_ui.open||self.automations_ui.busy{return;}
        let Some(editor)=self.automations_ui.editor.as_mut()else{return;};
        for (key,field) in &editor.fields{
            if editor.visible(key)&&!field.update(cx,|i,cx|i.form_action_ready(window,cx)){return;}
        }
        if !editor.advanced.update(cx,|i,cx|i.form_action_ready(window,cx)){return;}
        let document=match editor.draft(cx){
            Ok(value)=>value,
            Err(e)=>{editor.error=e;cx.notify();return;}
        };
        let review=editor.review.clone();
        let id=review.as_ref().and_then(|r|r["id"].as_str()).map(str::to_owned);
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{editor.error="Existing Runtime Host unavailable.".into();cx.notify();return;};
        self.automations_ui.busy=true;
        self.automations_ui.status="Saving definition in Runtime Host…".into();cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.save_automation(id.as_deref(),review.as_ref(),&document)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.automations_ui;
                state.busy=false;
                match result{
                    Ok(detail)=>{
                        let row=detail["automation"].clone();
                        state.selected=row["id"].as_str().map(str::to_owned);
                        if let Some(existing)=state.rows.iter_mut().find(|r|r["id"]==row["id"]){*existing=row;}
                        else{state.rows.push(row);state.total=state.total.saturating_add(1);}
                        state.detail=Some(detail);state.editor=None;state.tab="Overview";
                        state.status="Saved and read back from Runtime Host. Review the revision before approving.".into();
                    }
                    Err(_)=>{
                        // Keep the draft but never blindly retry a possibly applied write.
                        if let Some(editor)=state.editor.as_mut(){editor.error="Save not confirmed. Copy your draft if needed, cancel and refresh before retrying.".into();}
                        state.detail=None;
                        state.status="Save outcome unknown; refresh first.".into();
                        state.editor_locked=true;
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn render_automation_editor(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.automations_ui;
        let editor=state.editor.as_ref().expect("editor state");
        let mut form=div().id("automation-editor-scroll").flex().flex_col().gap_2().max_h(px(490.)).overflow_y_scroll();
        let section=|label:&str|div().mt_2().text_sm().child(label.to_owned());
        form=form.child(section("Definition"));
        for (key,label,_) in GENERAL{
            form=form.child(div().text_xs().text_color(rgb(MUTED)).child(label)).child(editor.fields[key].clone());
        }
        form=form.child(section("Schedule")).child(div().flex().gap_1().children([("oneTime","One-time"),("recurring","Recurring")].into_iter().map(|(key,label)|{
            native_components::compact_action(format!("automation-schedule-{key}"),if editor.schedule==key{format!("{label} ✓")}else{label.to_owned()},!state.busy&&!state.editor_locked)
                .on_click(cx.listener(move|view,_,_,cx|{if let Some(editor)=view.automations_ui.editor.as_mut(){editor.schedule=key;cx.notify();}}))
        })));
        for (key,label,_) in SCHEDULE{
            if editor.visible(key){form=form.child(div().text_xs().text_color(rgb(MUTED)).child(label)).child(editor.fields[key].clone());}
        }
        form=form.child(section("Target")).child(div().flex().flex_wrap().gap_1().children([("existingTab","Existing Tab"),("freshTab","Fresh Tab"),("managedWorkspace","Managed Workspace")].into_iter().map(|(key,label)|{
            native_components::compact_action(format!("automation-target-{key}"),if editor.target==key{format!("{label} ✓")}else{label.to_owned()},!state.busy&&!state.editor_locked)
                .on_click(cx.listener(move|view,_,_,cx|{if let Some(editor)=view.automations_ui.editor.as_mut(){editor.target=key;cx.notify();}}))
        })));
        for (key,label,_) in TARGET{
            if editor.visible(key){form=form.child(div().text_xs().text_color(rgb(MUTED)).child(label)).child(editor.fields[key].clone());}
        }
        if let Some(catalog)=self.runtime_catalog.as_ref(){
            form=form.child(div().text_xs().text_color(rgb(MUTED)).child("Registered workspaces (select to fill ID)"));
            for ws in catalog.workspaces.iter().filter(|w|!w.is_archived){
                let id=ws.id.clone();let project=ws.project_id.clone();let branch=ws.branch.clone();
                form=form.child(native_components::compact_action(format!("automation-workspace-{id}"),format!("{} · {}",ws.name,id),!state.busy&&!state.editor_locked)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if let Some(editor)=view.automations_ui.editor.as_mut(){
                            editor.fields["workspace_id"].update(cx,|i,cx|i.set_query(&id,cx));
                            editor.fields["projectId"].update(cx,|i,cx|i.set_query(&project,cx));
                            if let Some(branch)=branch.as_deref(){editor.fields["source_branch"].update(cx,|i,cx|i.set_query(branch,cx));}
                            cx.notify();
                        }
                    })));
            }
        }
        if editor.target!="existingTab"{
            form=form.child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_xs().text_color(rgb(MUTED)).child("Registered agent profiles"))
                .child(native_components::compact_action("automation-profile-refresh","Refresh Profiles",!self.agent_profiles_loading&&!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_agent_profiles(cx)))));
            for profile in &self.agent_profiles{
                let id=profile.id.clone();
                form=form.child(native_components::compact_action(format!("automation-profile-{id}"),format!("{} · {}",profile.name,profile.agent_type),!state.busy&&!state.editor_locked)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if let Some(editor)=view.automations_ui.editor.as_mut(){
                            editor.fields["agent_profile_id"].update(cx,|i,cx|i.set_query(&id,cx));
                            cx.notify();
                        }
                    })));
            }
        }
        form=form.child(section("Advanced policies")).child(div().text_xs().text_color(rgb(MUTED)).child("Existing policy fields are preserved. Edit the Classic JSON values here; the Host validates them."))
            .child(editor.advanced.clone());
        div().flex().flex_col().gap_2()
            .child(div().text_sm().child(if editor.review.is_some(){"Edit Automation"}else{"New Automation"}))
            .child(form)
            .child(div().text_xs().text_color(rgb(MUTED)).child(editor.error.clone()))
            .child(div().flex().gap_2()
                .child(native_components::compact_action("automation-editor-save","Save",!state.busy&&!state.editor_locked)
                    .on_click(cx.listener(|view,_,window,cx|view.save_automation_editor(window,cx))))
                .child(native_components::compact_action("automation-editor-cancel","Cancel",!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|{view.automations_ui.editor=None;view.automations_ui.editor_locked=false;view.refresh_automations(cx);})))).into_any_element()
    }
}
