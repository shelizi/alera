//! Classic Claude quota account and credential-variable settings.
use super::*;
use serde_json::{json,Value};

const ENV_FIELDS:[(&str,&str);5]=[
    ("kimiApiKey","Kimi API Key Variable"),("zaiApiKey","Z.ai API Key Variable"),
    ("zaiBaseUrl","Z.ai Base URL Variable"),("minimaxApiKey","MiniMax API Key Variable"),
    ("minimaxApiHost","MiniMax API Host Variable"),
];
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
    remove_confirm:Option<usize>,
}
impl QuotaSettingsUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        fn input(cx:&mut Context<Workbench>,hint:&str)->Entity<QuickOpenInput>{
            let field=cx.new(|cx|QuickOpenInput::with_placeholder(hint,cx));
            cx.observe(&field,|_,_,cx|cx.notify()).detach();
            field
        }
        Self{snapshot:None,busy:false,status:String::new(),editing:false,edit_index:None,
            alias:input(cx,"Account alias"),profile:input(cx,"CCS instance or absolute config directory"),
            usage_name:input(cx,"Optional usage name"),show_usage:true,
            environment:ENV_FIELDS.iter().map(|(_,label)|input(cx,label)).collect(),
            presence:None,remove_confirm:None}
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
        self.remove_confirm=None;
        self.alias.update(cx,|input,cx|input.set_query(row.and_then(|r|r["alias"].as_str()).unwrap_or(""),cx));
        self.profile.update(cx,|input,cx|input.set_query(row.and_then(|r|r["profile"].as_str()).unwrap_or(""),cx));
        self.usage_name.update(cx,|input,cx|input.set_query(row.and_then(|r|r["usageDisplayName"].as_str()).unwrap_or(""),cx));
        self.show_usage=row.and_then(|r|r["showInUsage"].as_bool()).unwrap_or(true);
    }
    fn install(&mut self,value:Value,cx:&mut Context<Workbench>){
        self.presence=None;self.remove_confirm=None;self.editing=false;self.edit_index=None;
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
            self.quota_settings_ui.status="Existing Runtime Host is unavailable.".into();cx.notify();return;
        };
        if let Some(request)=edit.as_mut(){
            let Some(revision)=self.quota_settings_ui.snapshot.as_ref().and_then(|v|v["revision"].as_i64())else{return;};
            request["expectedRevision"]=json!(revision);
        }
        let saving=edit.is_some();
        self.quota_settings_ui.busy=true;
        self.quota_settings_ui.status=if saving{"Saving shared quota settings…"}else{"Loading shared quota settings…"}.into();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.quota_settings(edit.as_ref())}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.quota_settings_ui;
                state.busy=false;
                match result{
                    Ok(value)=>{state.install(value,cx);state.status=if saving{"Saved and confirmed by Runtime Host."}else{"Quota settings loaded."}.into();}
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
        if alias.is_empty()||profile.is_empty()||profile=="default"||rows.iter().enumerate().any(|(i,row)|Some(i)!=state.edit_index&&(row["alias"]==alias||row["profile"]==profile)){
            state.status="Alias and profile are required, unique, and cannot use the default profile ID.".into();cx.notify();return;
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
        if self.quota_settings_ui.remove_confirm!=Some(index){
            self.quota_settings_ui.remove_confirm=Some(index);
            self.quota_settings_ui.status="Confirm removal of this account registration. Login files and history are not deleted.".into();
            cx.notify();return;
        }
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
        self.quota_settings_ui.status="Checking configured names on the Runtime Host…".into();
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
                    Ok(value)=>{state.presence=Some(value);state.status="Environment checked. No credential values displayed.".into();}
                    Err(_)=>{state.presence=None;state.status="Environment check unavailable or settings changed.".into();}
                }
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn render_quota_settings_row(&self,environment:bool,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.quota_settings_ui;
        let ready=state.ready();
        let mut panel=div().flex().flex_col().gap_2().p_3().bg(rgb(PANEL))
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child(if environment{"Credential Environment · Local Host"}else{"Claude Accounts · Local Host"}))
                .child(native_components::compact_action(if environment{"quota-env-refresh"}else{"quota-claude-refresh"},"Refresh",!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_quota_settings(cx)))));
        if environment{
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Only environment variable names are stored. Check Environment uses the existing Host quota refresh, not a secret-value display."));
            for (index,(key,label)) in ENV_FIELDS.iter().enumerate(){
                let presence=state.presence.as_ref().and_then(|v|v[*key].as_bool());
                let saved=state.snapshot.as_ref().and_then(|v|v["environment"][*key].as_str());
                let matches_saved=saved==Some(state.environment[index].read(cx).query().trim());
                let presence=if !matches_saved{"Not checked (unsaved)"}else{match presence{Some(true)=>"Present",Some(false)=>"Not present",None=>"Not checked"}};
                panel=panel.child(div().flex().items_center().justify_between().gap_2()
                    .child(div().text_xs().child(*label)).child(div().text_xs().text_color(rgb(MUTED)).child(presence)))
                    .child(state.environment[index].clone());
            }
            panel=panel.child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action("quota-env-save","Save Names",ready).on_click(cx.listener(|view,_,window,cx|view.save_quota_environment(window,cx))))
                .child(native_components::compact_action("quota-env-check","Check Environment",ready).on_click(cx.listener(|view,_,_,cx|view.check_quota_environment(cx)))));
        }else{
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Add a CCS instance name or absolute CLAUDE_CONFIG_DIR. Account registration does not sign in or copy credentials."));
            if let Some(snapshot)=state.snapshot.as_ref(){
                for (key,action,label) in [("claudeDefaultEnabled","defaultQuota","Default Claude Quotas"),("claudeDefaultShowInUsage","defaultUsage","Default Claude in Usage")]{
                    let enabled=snapshot[key].as_bool().unwrap_or(false);
                    panel=panel.child(div().flex().items_center().justify_between().gap_2()
                        .child(div().text_sm().child(label))
                        .child(native_components::compact_action(format!("quota-{action}"),if enabled{"On"}else{"Off"},ready&&!state.editing)
                            .on_click(cx.listener(move|view,_,_,cx|view.run_quota_settings(Some(json!({"action":action,"enabled":!enabled})),cx)))));
                }
                let rows=state.profiles();
                if rows.is_empty(){panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("No additional Claude accounts configured."));}
                for (index,row) in rows.iter().enumerate(){
                    let alias=row["alias"].as_str().unwrap_or("Account");
                    let profile=row["profile"].as_str().unwrap_or("");
                    let usage=if row["showInUsage"]==true{format!("Usage: {}",row["usageDisplayName"].as_str().unwrap_or(alias))}else{"Not shown in Usage".into()};
                    let key=format!("claude:{profile}");
                    let pinned=!self.quota_unpinned_keys().contains(&key);
                    let owner=cx.entity().downgrade();
                    let mut buttons=div().flex().flex_wrap().gap_1();
                    buttons=buttons.child(self.quota_pin_button(format!("claude-profile-pin-{index}"),key,pinned,true,owner));
                    for (delta,label) in [(-1_isize,"Earlier"),(1_isize,"Later")]{
                        let enabled=ready&&!state.editing&&index.checked_add_signed(delta).is_some_and(|i|i<rows.len());
                        buttons=buttons.child(native_components::compact_action(format!("claude-move-{index}-{delta}"),label,enabled)
                            .on_click(cx.listener(move|view,_,_,cx|view.change_claude_profile_order(index,delta,cx))));
                    }
                    buttons=buttons.child(native_components::compact_action(format!("claude-edit-{index}"),"Edit",ready&&!state.editing)
                        .on_click(cx.listener(move|view,_,_,cx|{view.quota_settings_ui.begin_edit(Some(index),cx);cx.notify();})))
                        .child(native_components::compact_action(format!("claude-remove-{index}"),if state.remove_confirm==Some(index){"Confirm Remove"}else{"Remove"},ready&&!state.editing)
                            .on_click(cx.listener(move|view,_,_,cx|view.remove_claude_profile(index,cx))));
                    panel=panel.child(div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(BORDER))
                        .child(div().text_sm().child(alias.to_owned())).child(div().text_xs().text_color(rgb(MUTED)).child(profile.to_owned()))
                        .child(div().text_xs().child(usage)).child(buttons));
                }
            }
            if state.editing{
                panel=panel.child(div().text_xs().child("Alias")).child(state.alias.clone())
                    .child(div().text_xs().child("CCS instance or config directory")).child(state.profile.clone())
                    .child(native_components::compact_action("claude-edit-show-usage",if state.show_usage{"Show in Usage ✓"}else{"Hide from Usage"},ready)
                        .on_click(cx.listener(|view,_,_,cx|{view.quota_settings_ui.show_usage=!view.quota_settings_ui.show_usage;cx.notify();})))
                    .child(div().text_xs().child("Usage name")).child(state.usage_name.clone())
                    .child(div().flex().gap_2()
                        .child(native_components::compact_action("claude-profile-save","Save Profile",ready).on_click(cx.listener(|view,_,window,cx|view.save_claude_profile(window,cx))))
                        .child(native_components::compact_action("claude-profile-cancel","Cancel",ready).on_click(cx.listener(|view,_,_,cx|{view.quota_settings_ui.editing=false;view.quota_settings_ui.edit_index=None;cx.notify();}))));
            }else{
                panel=panel.child(native_components::compact_action("claude-profile-add","Add Claude Account",ready)
                    .on_click(cx.listener(|view,_,_,cx|{view.quota_settings_ui.begin_edit(None,cx);cx.notify();})));
            }
        }
        panel.child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone())).into_any_element()
    }
}
