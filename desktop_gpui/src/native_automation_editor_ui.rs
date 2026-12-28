//! Classic's New, Edit and Clone Automation form. The Host keeps the schedule
//! and target as externally tagged enums with snake_case fields.
use super::*;
use super::choice_ui::OVERLAPS;
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui_kit::component::scroll::ScrollableElement as _;
use std::collections::BTreeMap;

type Values=BTreeMap<&'static str,String>;

/// Typed fields, in form order: key, label, multiline.
const TEXT_FIELDS:[(&str,&str,bool);23]=[
    ("name","Name",false),("slug","Slug",false),("description","Description",true),
    ("tagIds","Tag Ids (Comma-separated)",false),("promptTemplate","Prompt Template",true),
    ("cron","Five-field Cron",false),("at","Run At (UTC)",false),("timezone","IANA Timezone",false),
    ("start_at","Start At (Optional ISO-8601 UTC)",false),("end_at","End At (Optional ISO-8601 UTC)",false),
    ("max_scheduled_runs","Maximum Scheduled Runs (Optional)",false),
    ("conversation_id","Agent Conversation ID",false),("source_branch","Source Branch",false),("name_template","Workspace Name Template",false),
    ("precheck","Precheck Command (Optional)",false),("precheckTimeout","Precheck Timeout (Seconds)",false),
    ("queueCap","Queue Cap (Maximum 10)",false),("inactivityTimeoutSeconds","Inactivity Timeout (Seconds)",false),
    ("heartbeatIntervalSeconds","Heartbeat Interval (Seconds)",false),("retryMaxAttempts","Retry Attempts (Maximum 3)",false),
    ("retryBackoffSeconds","Retry Backoff (Seconds)",false),("circuitFailureThreshold","Circuit Failure Threshold",false),
    ("circuitOpenSeconds","Circuit Open (Seconds)",false),
];
/// Whole-number policies with Classic's default and accepted range.
const NUMBERS:[(&str,i64,i64,i64);7]=[
    ("queueCap",10,1,10),("inactivityTimeoutSeconds",7200,1,86400),("heartbeatIntervalSeconds",60,1,86400),("retryMaxAttempts",3,1,3),
    ("retryBackoffSeconds",60,1,86400),("circuitFailureThreshold",3,1,100),("circuitOpenSeconds",900,1,86400),
];
const SCHEDULES:[&str;2]=["recurring","oneTime"];
const TARGETS:[&str;3]=["existingTab","freshTab","managedWorkspace"];

pub(super) fn choice_label(value:&str)->&str{
    match value{
        "recurring"=>"Recurring","oneTime"=>"One-time","existingTab"=>"Existing Tab","freshTab"=>"Fresh Tab","managedWorkspace"=>"Managed Workspace",
        "wait"=>"Wait","parallel"=>"Parallel","preserve"=>"Preserve","onSuccess"=>"On Success",
        other=>OVERLAPS.iter().find(|(id,_)|*id==other).map_or(other,|(_,label)|*label),
    }
}

fn field_label(key:&str)->&'static str{
    TEXT_FIELDS.iter().find(|field|field.0==key).map_or("",|field|field.1)
}

/// Every form value of a saved definition, or Classic's defaults for a new one.
fn form_values(locale:UiLocale,document:Option<&Value>)->Values{
    let empty=json!({});
    let doc=document.unwrap_or(&empty);
    let text=|value:&Value|match value{Value::String(s)=>s.clone(),Value::Number(n)=>n.to_string(),_=>String::new()};
    let or=|value:&Value,fallback:&str|{let value=text(value);if value.is_empty(){fallback.to_owned()}else{value}};
    let kind=|value:&Value,kinds:&[&'static str],fallback:&'static str|kinds.iter().copied().find(|kind|value.get(*kind).is_some()).unwrap_or(fallback);
    let schedule_kind=kind(&doc["schedule"],&SCHEDULES,"recurring");
    let target_kind=kind(&doc["target"],&TARGETS,"freshTab");
    let schedule=&doc["schedule"][schedule_kind];
    let target=&doc["target"][target_kind];
    let new=document.is_none();
    let mut values=Values::from([
        ("name",if new{tr(locale,"Daily Automation")}else{text(&doc["name"])}),
        ("slug",if new{"daily-automation".into()}else{text(&doc["slug"])}),
        ("description",text(&doc["description"])),
        ("projectId",text(&doc["projectId"])),
        ("tagIds",doc["tagIds"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")),
        ("promptTemplate",if new{tr(locale,"Review the current workspace and report the result.")}else{text(&doc["promptTemplate"])}),
        ("schedule",schedule_kind.into()),
        ("cron",or(&schedule["cron"],"0 9 * * 1-5")),
        ("at",text(&schedule["at"])),
        ("timezone",or(&schedule["timezone"],"UTC")),
        ("start_at",text(&schedule["start_at"])),
        ("end_at",text(&schedule["end_at"])),
        ("max_scheduled_runs",text(&schedule["max_scheduled_runs"])),
        ("target",target_kind.into()),
        ("workspace_id",text(&target[if target_kind=="managedWorkspace"{"source_workspace_id"}else{"workspace_id"}])),
        ("tab_id",text(&target["tab_id"])),
        ("conversation_id",text(&target["conversation_id"])),
        ("agent_profile_id",text(&target["agent_profile_id"])),
        ("source_branch",or(&target["source_branch"],"main")),
        ("name_template",or(&target["name_template"],"auto-{{automation.slug}}-{{run.number}}")),
        ("precheck",text(&doc["precheck"]["command"])),
        ("precheckTimeout",or(&doc["precheck"]["timeoutSeconds"],"120")),
        ("setupPolicy",or(&doc["setupPolicy"],"wait")),
        ("overlapPolicy",or(&doc["overlapPolicy"],"skip")),
        ("misfirePolicy",or(&doc["misfirePolicy"],"skip")),
        ("cleanupPolicy",or(&doc["cleanupPolicy"],"preserve")),
    ]);
    for (key,default,_,_) in NUMBERS{values.insert(key,or(&doc[key],&default.to_string()));}
    values
}

/// Build the Host document, or say what is wrong in the user's language.
/// Fields Classic does not show are carried over from `base` unchanged.
fn build_document(locale:UiLocale,values:&Values,notify:bool,base:Option<&Value>)->Result<Value,String>{
    let text=|key:&str|values.get(key).map(|v|v.trim()).unwrap_or_default();
    let optional=|key:&str|{let value=text(key);if value.is_empty(){Value::Null}else{json!(value)}};
    let missing=|key:&str|format!("{}: {}",tr(locale,field_label(key)),tr(locale,"This field is required."));
    let required=|key:&str|{let value=text(key);if value.is_empty(){Err(missing(key))}else{Ok(json!(value))}};
    let number=|key:&str,min:i64,max:i64|text(key).parse::<i64>().map(|n|n.clamp(min,max))
        .map_err(|_|format!("{}: {}",tr(locale,field_label(key)),tr(locale,"Enter a whole number.")));
    if ["name","slug","promptTemplate"].iter().any(|key|text(key).is_empty()){
        return Err(tr(locale,"Name, slug, and prompt template are required."));
    }
    if let Some(error)=prompt_template_error(locale,text("promptTemplate")){return Err(error);}
    let target_kind=text("target");
    let ids:&[&str]=if target_kind=="existingTab"{&["workspace_id","tab_id","conversation_id"]}else{&["workspace_id","agent_profile_id"]};
    if ids.iter().any(|key|text(key).is_empty()){
        return Err(tr(locale,if target_kind=="existingTab"{"The existing tab requires workspace, tab, and conversation ids."}else{"The selected target requires its ids."}));
    }
    let mut document=base.and_then(Value::as_object).cloned().unwrap_or_default();
    document.entry("misfireGraceSeconds").or_insert(json!(900));
    for key in ["name","slug","description","promptTemplate","setupPolicy","overlapPolicy","misfirePolicy"]{document.insert(key.into(),json!(text(key)));}
    // An unset policy already means "preserve"; do not turn opening and saving
    // into a change that needs a new approval.
    if text("cleanupPolicy")!="preserve"||!document.get("cleanupPolicy").is_some_and(Value::is_null){
        document.insert("cleanupPolicy".into(),json!(text("cleanupPolicy")));
    }
    document.insert("projectId".into(),optional("projectId"));
    document.insert("tagIds".into(),json!(text("tagIds").split(',').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>()));
    document.insert("notifyOnSuccess".into(),json!(notify));
    for (key,_,min,max) in NUMBERS{document.insert(key.into(),json!(number(key,min,max)?));}
    let precheck=if text("precheck").is_empty(){Value::Null}else{
        let mut precheck=document.get("precheck").filter(|v|v.is_object()).cloned().unwrap_or_else(||json!({}));
        precheck["command"]=json!(text("precheck"));
        precheck["timeoutSeconds"]=json!(number("precheckTimeout",1,3600)?);
        precheck
    };
    document.insert("precheck".into(),precheck);
    let schedule=if text("schedule")=="oneTime"{
        json!({"oneTime":{"at":required("at")?,"timezone":required("timezone")?}})
    }else{
        let limit=if text("max_scheduled_runs").is_empty(){Value::Null}else{json!(number("max_scheduled_runs",1,i64::MAX)?)};
        json!({"recurring":{"cron":required("cron")?,"timezone":required("timezone")?,"start_at":optional("start_at"),"end_at":optional("end_at"),"max_scheduled_runs":limit}})
    };
    document.insert("schedule".into(),schedule);
    let target=match target_kind{
        "existingTab"=>json!({"existingTab":{"workspace_id":text("workspace_id"),"tab_id":text("tab_id"),"conversation_id":text("conversation_id")}}),
        "managedWorkspace"=>json!({"managedWorkspace":{"source_workspace_id":text("workspace_id"),"source_branch":required("source_branch")?,
            "name_template":required("name_template")?,"agent_profile_id":text("agent_profile_id")}}),
        _=>json!({"freshTab":{"workspace_id":text("workspace_id"),"agent_profile_id":text("agent_profile_id")}}),
    };
    document.insert("target".into(),target);
    Ok(Value::Object(document))
}

pub(super) struct AutomationEditor{
    /// The saved row being edited; none for a new or cloned automation.
    review:Option<Value>,
    base:Option<Value>,
    inputs:BTreeMap<&'static str,Entity<QuickOpenInput>>,
    choices:Values,
    notify:bool,
    /// A save the Host did not confirm may still have been applied.
    unconfirmed:bool,
    error:String,
}
impl AutomationEditor{
    fn new(review:Option<Value>,document:Option<Value>,cx:&mut Context<Workbench>)->Option<Self>{
        let mut choices=form_values(ui_locale(cx),document.as_ref());
        if choices["at"].is_empty(){choices.insert("at",chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());}
        let mut inputs=BTreeMap::new();
        for (key,_,multiline) in TEXT_FIELDS{
            let value=choices.remove(key).unwrap_or_default();
            let input=cx.new(|cx|QuickOpenInput::automation_input("",multiline,cx));
            if !input.update(cx,|input,cx|input.set_query(&value,cx)){return None;}
            cx.observe(&input,|_,_,cx|cx.notify()).detach();
            inputs.insert(key,input);
        }
        Some(Self{review,notify:document.as_ref().is_some_and(|d|d["notifyOnSuccess"]==true),base:document,inputs,choices,unconfirmed:false,error:String::new()})
    }
    fn choice(&self,key:&str)->&str{self.choices.get(key).map(String::as_str).unwrap_or_default()}
}

impl Workbench{
    fn open_automation_editor(&mut self,title:&str,review:Option<Value>,document:Option<Value>,window:&mut Window,cx:&mut Context<Self>){
        let Some(editor)=AutomationEditor::new(review,document,cx)else{
            self.automation_notice(ToastTone::Error,"This automation is too large for the editor.",cx);return;
        };
        self.automations_ui.editor=Some(editor);
        self.refresh_agent_profiles(cx);
        self.open_automation_layer(title,560.0,Self::render_automation_editor,window,cx);
    }
    pub(super) fn begin_automation_editor(&mut self,editing:bool,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        if !editing{return self.open_automation_editor("New Automation",None,None,window,cx);}
        let Some(detail)=self.automations_ui.detail.as_ref().filter(|detail|automation_change_allowed(detail,"edit"))else{return;};
        let (review,document)=(detail["automation"].clone(),detail["definition"].clone());
        self.open_automation_editor("Edit Automation",Some(review),Some(document),window,cx);
    }
    pub(super) fn clone_automation_editor(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let Some(mut document)=self.automations_ui.detail.as_ref().map(|detail|detail["definition"].clone()).filter(Value::is_object)else{return;};
        document["name"]=json!(format!("{} Copy",document["name"].as_str().unwrap_or_default()));
        document["slug"]=json!(format!("{}-copy",document["slug"].as_str().unwrap_or_default()));
        self.open_automation_editor("New Automation",None,Some(document),window,cx);
    }
    fn save_automation_editor(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.automations_ui.busy{return;}
        let locale=self.settings_menu_locale;
        let bridge=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok());
        let Some(editor)=self.automations_ui.editor.as_mut().filter(|editor|!editor.unconfirmed)else{return;};
        // An unfinished IME candidate is not part of the value yet.
        for input in editor.inputs.values(){
            if !input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        }
        let mut values=editor.choices.clone();
        for (key,input) in &editor.inputs{values.insert(key,input.read(cx).query().to_owned());}
        let document=match build_document(locale,&values,editor.notify,editor.base.as_ref()){
            Ok(document)=>document,
            Err(error)=>{editor.error=error;cx.notify();return;}
        };
        let Some(bridge)=bridge else{editor.error=tr(locale,"Runtime Host is unavailable.");cx.notify();return;};
        editor.error.clear();
        let review=editor.review.clone();
        let id=review.as_ref().and_then(|r|r["id"].as_str()).map(str::to_owned);
        let message=if id.is_some(){"Automation saved"}else{"Automation created"};
        self.automations_ui.busy=true;cx.notify();
        cx.spawn_in(window,async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.save_automation(id.as_deref(),review.as_ref(),&document)}).await;
            let _=owner.update_in(cx,|view,window,cx|{
                let state=&mut view.automations_ui;
                state.busy=false;
                match result{
                    Ok(detail)=>{
                        let row=detail["automation"].clone();
                        state.selected=row["id"].as_str().map(str::to_owned);
                        if let Some(existing)=state.rows.iter_mut().find(|r|r["id"]==row["id"]){*existing=row;}else{state.rows.push(row);}
                        state.detail=Some(detail);state.editor=None;state.tab="Overview";
                        window.close_dialog(cx);
                        view.automation_notice(ToastTone::Success,message,cx);
                    }
                    Err(_)=>{
                        // Keep the text, but never offer to repeat a write that may have been applied.
                        if let Some(editor)=state.editor.as_mut(){
                            editor.error=tr(locale,"The save was not confirmed. Copy what you need, close this form and refresh before trying again.");
                            editor.unconfirmed=true;
                        }
                        state.detail=None;
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    fn automation_choice(&self,key:&'static str,label:&str,options:Vec<PickerOption>,cx:&mut Context<Self>)->gpui::Div{
        let locale=self.settings_menu_locale;
        let Some(editor)=self.automations_ui.editor.as_ref()else{return div();};
        let enabled=!self.automations_ui.busy&&!editor.unconfirmed;
        labelled(tr(locale,label),picker(format!("automation-editor-{key}"),tr(locale,"Select..."),options,editor.choice(key),enabled,
            Rc::new(move|view,value,cx|{if let Some(editor)=view.automations_ui.editor.as_mut(){editor.choices.insert(key,value);cx.notify();}}),cx))
    }
    fn render_automation_editor(&self,height:f32,cx:&mut Context<Self>)->gpui::AnyElement{
        let locale=self.settings_menu_locale;
        let state=&self.automations_ui;
        let Some(editor)=state.editor.as_ref()else{return div().into_any_element();};
        let text=|key:&str|labelled(tr(locale,field_label(key)),editor.inputs[key].clone());
        let fixed=|values:&[&str]|values.iter().map(|value|PickerOption::new(*value,tr(locale,choice_label(value)))).collect::<Vec<_>>();
        let pair=|left:gpui::Div,right:gpui::Div|div().w_full().flex().gap(px(12.0)).child(left.flex_1()).child(right.flex_1());
        let (project,workspace)=(editor.choice("projectId"),editor.choice("workspace_id"));
        let (mut projects,mut workspaces)=(vec![PickerOption::new("",tr(locale,"None"))],Vec::new());
        if let Some(catalog)=self.runtime_catalog.as_ref(){
            projects.extend(catalog.projects.iter().map(|p|PickerOption::new(p.id.clone(),p.name.clone())));
            workspaces.extend(catalog.workspaces.iter().filter(|w|!w.is_archived&&(project.is_empty()||w.project_id==project))
                .map(|w|PickerOption::new(w.id.clone(),w.name.clone())));
        }
        let recurring=editor.choice("schedule")=="recurring";
        let target=editor.choice("target");
        let mut form=div().pr(px(12.0)).flex().flex_col().gap(px(12.0))
            .child(text("name")).child(text("slug")).child(text("description"))
            .child(self.automation_choice("projectId","Project (Optional)",projects,cx))
            .child(text("tagIds")).child(text("promptTemplate"))
            .child(self.automation_choice("schedule","Schedule",fixed(&SCHEDULES),cx))
            .child(text(if recurring{"cron"}else{"at"})).child(text("timezone"));
        if recurring{form=form.child(text("start_at")).child(text("end_at")).child(text("max_scheduled_runs"));}
        form=form.child(self.automation_choice("target","Target",fixed(&TARGETS),cx))
            .child(self.automation_choice("workspace_id",if target=="managedWorkspace"{"Source Workspace"}else{"Workspace"},workspaces,cx));
        if target=="existingTab"{
            let tabs=self.terminals.sessions.iter().filter(|s|s.workspace_id==workspace).map(|s|{
                let short=s.tab_id.chars().take(8).collect::<String>();
                PickerOption::new(s.tab_id.clone(),format!("{} · {short}",s.agent_type.as_deref().unwrap_or("Terminal")))
            }).collect();
            form=form.child(self.automation_choice("tab_id","Tab",tabs,cx)).child(text("conversation_id"));
        }else{
            let profiles=self.agent_profiles.iter().map(|p|PickerOption::new(p.id.clone(),p.name.clone())).collect();
            form=form.child(self.automation_choice("agent_profile_id","Agent Profile",profiles,cx));
        }
        if target=="managedWorkspace"{form=form.child(text("source_branch")).child(text("name_template"));}
        let setup=self.automation_choice("setupPolicy","Setup",fixed(&["wait","parallel","skip"]),cx);
        let overlap=self.automation_choice("overlapPolicy","Overlap",fixed(&["skip","runLatestOnce","queue","forceParallel"]),cx);
        let misfire=self.automation_choice("misfirePolicy","Misfire",fixed(&["skip","runLatestOnce","queue"]),cx);
        let cleanup=self.automation_choice("cleanupPolicy","Cleanup",fixed(&["preserve","onSuccess"]),cx);
        form=form.child(text("precheck")).child(text("precheckTimeout"))
            .child(pair(setup,overlap)).child(pair(misfire,cleanup))
            .child(text("queueCap")).child(text("inactivityTimeoutSeconds")).child(text("heartbeatIntervalSeconds"))
            .child(pair(text("retryMaxAttempts"),text("retryBackoffSeconds")))
            .child(pair(text("circuitFailureThreshold"),text("circuitOpenSeconds")))
            .child(switch_row("automation-editor-notify",tr(locale,"Notify On Success"),None,editor.notify,!state.busy,
                |view,checked,cx|{if let Some(editor)=view.automations_ui.editor.as_mut(){editor.notify=checked;cx.notify();}},cx));
        div().flex().flex_col().gap(px(12.0))
            .child(div().h(px(height)).child(div().size_full().overflow_y_scrollbar().child(form)))
            .when(!editor.error.is_empty(),|body|body.child(div().text_sm().text_color(rgb(AGENT_BLOCKED)).child(tr_message(locale, &editor.error))))
            .child(div().flex().justify_end().gap_2()
                .child(native_components::compact_action("automation-editor-cancel",tr(locale,"Cancel"),!state.busy)
                    .on_click(cx.listener(|view,_,window,cx|{
                        window.close_dialog(cx);
                        if view.automations_ui.editor.take().is_some_and(|editor|editor.unconfirmed){view.refresh_automations(cx);}
                    })))
                .child(native_components::action_button("automation-editor-save",tr(locale,"Save Automation"),true,false).disabled(state.busy||editor.unconfirmed)
                    .loading(state.busy)
                    .on_click(cx.listener(|view,_,window,cx|view.save_automation_editor(window,cx)))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    fn saved(schedule:Value,target:Value)->Value{
        json!({"name":"Daily","slug":"daily","description":"d","projectId":"p","tagIds":["a","b"],"promptTemplate":"Run {{run.number}}",
            "schedule":schedule,"target":target,"setupPolicy":"skip","cleanupPolicy":null,"overlapPolicy":"forceParallel","queueCap":4,
            "inactivityTimeoutSeconds":100,"heartbeatIntervalSeconds":30,"misfireGraceSeconds":17,"misfirePolicy":"queue","retryMaxAttempts":2,
            "retryBackoffSeconds":5,"circuitFailureThreshold":9,"circuitOpenSeconds":8,"precheck":{"command":"make","timeoutSeconds":7},"notifyOnSuccess":true})
    }

    #[test]
    fn opening_and_saving_a_definition_changes_nothing(){
        for (schedule,target) in [
            (json!({"recurring":{"cron":"1 2 * * *","timezone":"Asia/Taipei","start_at":null,"end_at":"2027-01-01T00:00:00Z","max_scheduled_runs":3}}),
                json!({"managedWorkspace":{"source_workspace_id":"w","source_branch":"dev","name_template":"n","agent_profile_id":"a"}})),
            (json!({"oneTime":{"at":"2027-01-01T00:00:00Z","timezone":"UTC"}}),json!({"existingTab":{"workspace_id":"w","tab_id":"t","conversation_id":"c"}})),
            (json!({"oneTime":{"at":"2027-01-01T00:00:00Z","timezone":"UTC"}}),json!({"freshTab":{"workspace_id":"w","agent_profile_id":"a"}})),
        ]{
            let document=saved(schedule,target);
            assert_eq!(build_document(UiLocale::English,&form_values(UiLocale::English,Some(&document)),true,Some(&document)).unwrap(),document);
        }
    }

    #[test]
    fn a_new_automation_needs_only_its_target(){
        let mut values=form_values(UiLocale::English,None);
        assert_eq!(build_document(UiLocale::English,&values,false,None).unwrap_err(),"The selected target requires its ids.");
        values.insert("workspace_id","w".into());
        values.insert("agent_profile_id","a".into());
        let document=build_document(UiLocale::English,&values,false,None).unwrap();
        assert_eq!(document["schedule"]["recurring"]["cron"],"0 9 * * 1-5");
        assert_eq!(document["target"]["freshTab"]["agent_profile_id"],"a");
        assert_eq!((&document["cleanupPolicy"],&document["precheck"],&document["misfireGraceSeconds"]),(&json!("preserve"),&Value::Null,&json!(900)));
    }

    #[test]
    fn numbers_stay_in_range_and_typing_mistakes_are_named(){
        let mut values=form_values(UiLocale::English,None);
        values.insert("workspace_id","w".into());
        values.insert("agent_profile_id","a".into());
        values.insert("queueCap","50".into());
        assert_eq!(build_document(UiLocale::English,&values,false,None).unwrap()["queueCap"],10);
        values.insert("queueCap","many".into());
        assert_eq!(build_document(UiLocale::English,&values,false,None).unwrap_err(),"Queue Cap (Maximum 10): Enter a whole number.");
    }
}
