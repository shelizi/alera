//! Classic Claude quota account and credential-variable settings.
use super::*;
use serde_json::{json,Value};

#[path = "native_settings_quotas_ui.rs"]
mod native_settings_quotas_ui;

const ENV_FIELDS:[(&str,&str);5]=[
    ("kimiApiKey","Kimi API Key Variable"),("zaiApiKey","Z.ai API Key Variable"),
    ("zaiBaseUrl","Z.ai Base URL Variable"),("minimaxApiKey","MiniMax API Key Variable"),
    ("minimaxApiHost","MiniMax API Host Variable"),
];
const ENV_HINTS:[&str;5]=["KIMI_API_KEY","ZAI_API_KEY","ZAI_BASE_URL","MINIMAX_API_KEY","MINIMAX_API_HOST"];
pub(super) struct QuotaSettingsUi{
    snapshot:Option<Value>,
    busy:bool,
    status:String,
    editing:bool,
    edit_index:Option<usize>,
    alias:Entity<QuickOpenInput>,
    profile:Entity<QuickOpenInput>,
    usage_name:Entity<QuickOpenInput>,
    show_usage:bool,
    environment:Vec<Entity<QuickOpenInput>>,
    presence:Option<Value>,
}
impl QuotaSettingsUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        fn input(cx:&mut Context<Workbench>,hint:&str)->Entity<QuickOpenInput>{
            let field=cx.new(|cx|QuickOpenInput::with_placeholder(hint,cx));
            cx.observe(&field,|_,_,cx|cx.notify()).detach();
            field
        }
        Self{snapshot:None,busy:false,status:String::new(),editing:false,edit_index:None,
            alias:input(cx,"ccwork"),profile:input(cx,"work or an absolute directory"),
            usage_name:input(cx,"Work"),show_usage:true,
            environment:ENV_HINTS.iter().map(|hint|input(cx,hint)).collect(),
            presence:None}
    }
    fn profiles(&self)->Vec<Value>{
        self.snapshot.as_ref().and_then(|v|v["claudeProfiles"].as_array()).cloned().unwrap_or_default()
    }
    fn begin_edit(&mut self,index:Option<usize>,cx:&mut Context<Workbench>){
        if self.busy||self.snapshot.is_none(){return;}
        let rows=self.profiles();
        let row=index.and_then(|i|rows.get(i));
        if index.is_some()&&row.is_none(){return;}
        self.editing=true;
        self.edit_index=index;
        self.alias.update(cx,|input,cx|input.set_query(row.and_then(|r|r["alias"].as_str()).unwrap_or(""),cx));
        self.profile.update(cx,|input,cx|input.set_query(row.and_then(|r|r["profile"].as_str()).unwrap_or(""),cx));
        self.usage_name.update(cx,|input,cx|input.set_query(row.and_then(|r|r["usageDisplayName"].as_str()).unwrap_or(""),cx));
        self.show_usage=row.and_then(|r|r["showInUsage"].as_bool()).unwrap_or(true);
    }
    fn install(&mut self,value:Value,cx:&mut Context<Workbench>){
        self.presence=None;self.editing=false;self.edit_index=None;
        for (index,(key,_)) in ENV_FIELDS.iter().enumerate(){
            let text=value["environment"][*key].as_str().unwrap_or("");
            self.environment[index].update(cx,|input,cx|input.set_query(text,cx));
        }
        self.snapshot=Some(value);
    }
    fn ready(&self)->bool{self.snapshot.is_some()&&!self.busy}
}

impl Workbench{
    pub(super) fn refresh_quota_settings(&mut self,cx:&mut Context<Self>){self.run_quota_settings(None,cx);}
    fn run_quota_settings(&mut self,mut edit:Option<Value>,cx:&mut Context<Self>){
        if self.quota_settings_ui.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.quota_settings_ui.status="Quota settings need a running Alera runtime.".into();cx.notify();return;
        };
        if let Some(request)=edit.as_mut(){
            let Some(revision)=self.quota_settings_ui.snapshot.as_ref().and_then(|v|v["revision"].as_i64())else{return;};
            request["expectedRevision"]=json!(revision);
        }
        let saving=edit.is_some();
        self.quota_settings_ui.busy=true;
        self.quota_settings_ui.status=if saving{"Saving..."}else{"Loading..."}.into();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.quota_settings(edit.as_ref())}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.quota_settings_ui;
                state.busy=false;
                match result{
                    Ok(value)=>{state.install(value,cx);state.status.clear();}
                    Err(_)=>{state.snapshot=None;state.presence=None;state.status="Settings unavailable or changed. Refresh before retrying.".into();}
                }
                cx.notify();
            });
        }).detach();
    }
    fn save_claude_profile(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let state=&mut self.quota_settings_ui;
        if !state.ready()||!state.editing{return;}
        for field in [&state.alias,&state.profile,&state.usage_name]{
            if !field.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        }
        let alias=state.alias.read(cx).query().trim().to_owned();
        let profile=state.profile.read(cx).query().trim().to_owned();
        let name=state.usage_name.read(cx).query().trim().to_owned();
        let mut rows=state.profiles();
        if alias.is_empty()||profile.is_empty()||profile=="default"{
            state.status="Alias and profile are required.".into();cx.notify();return;
        }
        if rows.iter().enumerate().any(|(i,row)|Some(i)!=state.edit_index&&(row["alias"]==alias||row["profile"]==profile)){
            state.status="Alias and profile must be unique.".into();cx.notify();return;
        }
        let row=json!({"alias":alias,"profile":profile,"showInUsage":state.show_usage,"usageDisplayName":if name.is_empty(){Value::Null}else{json!(name)}});
        if let Some(index)=state.edit_index{
            if let Some(target)=rows.get_mut(index){*target=row;}else{return;}
        }else{rows.push(row);}
        self.run_quota_settings(Some(json!({"action":"profiles","profiles":rows})),cx);
    }
    fn change_claude_profile_order(&mut self,index:usize,delta:isize,cx:&mut Context<Self>){
        if !self.quota_settings_ui.ready()||self.quota_settings_ui.editing{return;}
        let mut rows=self.quota_settings_ui.profiles();
        let Some(target)=index.checked_add_signed(delta).filter(|i|*i<rows.len())else{return;};
        if index>=rows.len(){return;}
        rows.swap(index,target);
        self.run_quota_settings(Some(json!({"action":"profiles","profiles":rows})),cx);
    }
    fn remove_claude_profile(&mut self,index:usize,cx:&mut Context<Self>){
        if !self.quota_settings_ui.ready()||self.quota_settings_ui.editing{return;}
        let mut rows=self.quota_settings_ui.profiles();
        if index>=rows.len(){return;}
        rows.remove(index);
        self.run_quota_settings(Some(json!({"action":"profiles","profiles":rows})),cx);
    }
    fn save_quota_environment(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let state=&mut self.quota_settings_ui;
        if !state.ready(){return;}
        let mut env=serde_json::Map::new();
        for (index,(key,_)) in ENV_FIELDS.iter().enumerate(){
            let field=&state.environment[index];
            if !field.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
            let text=field.read(cx).query().trim();
            if text.is_empty()||text.len()>128||!text.bytes().next().is_some_and(|b|b.is_ascii_alphabetic()||b==b'_')
                ||!text.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){
                state.status="Enter environment variable names only, not API keys or values.".into();cx.notify();return;
            }
            env.insert((*key).into(),json!(text));
        }
        self.run_quota_settings(Some(json!({"action":"environment","environment":env})),cx);
    }
    fn check_quota_environment(&mut self,cx:&mut Context<Self>){
        if !self.quota_settings_ui.ready(){return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        let names=self.quota_settings_ui.snapshot.as_ref().unwrap()["environment"].clone();
        self.quota_settings_ui.busy=true;
        self.quota_settings_ui.status="Checking configured names...".into();
        self.quota_settings_ui.presence=None;
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{
                // Reuse Classic's quota snapshot presence map. It may refresh
                // providers as well; only the five saved presence bits are retained.
                let before=bridge.quota_settings(None)?;
                if before["environment"]!=names{return Err(std::io::Error::other("Quota settings changed"));}
                let response=bridge.agent_quota_snapshot(true,None,None)?;
                let after=bridge.quota_settings(None)?;
                if after["environment"]!=names||after["revision"]!=before["revision"]{return Err(std::io::Error::other("Quota settings changed"));}
                let mut present=serde_json::Map::new();
                for (key,_) in ENV_FIELDS{
                    if let Some(name)=names[key].as_str(){
                        if let Some(value)=response["environment"].get(name).and_then(Value::as_bool){present.insert(key.into(),json!(value));}
                    }
                }
                Ok::<Value,std::io::Error>(Value::Object(present))
            }).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.quota_settings_ui;
                state.busy=false;
                match result{
                    Ok(value)=>{state.presence=Some(value);state.status="".into();}
                    Err(_)=>{state.presence=None;state.status="Environment check unavailable or settings changed.".into();}
                }
                cx.notify();
            });
        }).detach();
    }
}
