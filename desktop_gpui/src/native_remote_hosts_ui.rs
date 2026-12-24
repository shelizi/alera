//! SSH target management uses Classic's catalog and bootstrap RPCs.
use super::*;
use serde_json::{json,Value};

#[path = "native_settings_remote_hosts_ui.rs"]
mod native_settings_remote_hosts_ui;

pub(super) struct RemoteHostsUi{
    targets:Vec<Value>,
    loaded:bool,
    selected:Option<String>,
    base:Option<Value>,
    plan:Option<Value>,
    busy:bool,
    /// Show the plan of a host as soon as its edited settings are saved.
    plan_after_save:bool,
    status:String,
    alias:Entity<QuickOpenInput>,
    host:Entity<QuickOpenInput>,
    username:Entity<QuickOpenInput>,
    port:Entity<QuickOpenInput>,
    install_dir:Entity<QuickOpenInput>,
    platform:String,
    arch:String,
    auth:String,
}
impl RemoteHostsUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        fn input(cx:&mut Context<Workbench>,hint:&str)->Entity<QuickOpenInput>{
            let field=cx.new(|cx|QuickOpenInput::with_placeholder(hint,cx));
            cx.observe(&field,|_,_,cx|cx.notify()).detach();
            field
        }
        let port=input(cx,"22");port.update(cx,|i,cx|i.set_query("22",cx));
        Self{targets:Vec::new(),loaded:false,selected:None,base:None,plan:None,busy:false,plan_after_save:false,status:String::new(),
            alias:input(cx,""),host:input(cx,""),username:input(cx,""),port,install_dir:input(cx,"Default per platform"),
            platform:String::new(),arch:String::new(),auth:"agent".into()}
    }
    fn select(&mut self,id:Option<String>,cx:&mut Context<Workbench>){
        let row=id.as_ref().and_then(|id|self.targets.iter().find(|r|r["id"]==*id)).cloned();
        self.selected=row.as_ref().and_then(|r|r["id"].as_str()).map(str::to_owned);
        self.base=row;
        self.plan=None;self.plan_after_save=false;
        let v=self.base.as_ref();
        for (field,key,default) in [(&self.alias,"alias",""),(&self.host,"host",""),(&self.username,"username",""),(&self.install_dir,"installDir","")]{
            let text=v.and_then(|r|r[key].as_str()).unwrap_or(default);
            field.update(cx,|i,cx|i.set_query(text,cx));
        }
        let port=v.and_then(|r|r["port"].as_u64()).unwrap_or(22).to_string();
        self.port.update(cx,|i,cx|i.set_query(&port,cx));
        self.platform=v.and_then(|r|r["platform"].as_str()).unwrap_or("").into();
        self.arch=v.and_then(|r|r["arch"].as_str()).unwrap_or("").into();
        self.auth=v.and_then(|r|r["authKind"].as_str()).unwrap_or("agent").into();
    }
    fn selected_row(&self)->Option<&Value>{
        self.selected.as_ref().and_then(|id|self.targets.iter().find(|r|r["id"]==*id))
    }
    fn installing(&self)->bool{self.selected_row().is_some_and(|r|r["bootstrapStatus"]=="installing")}
    fn draft(&self,cx:&App)->Option<Value>{
        let alias=self.alias.read(cx).query().trim();
        let host=self.host.read(cx).query().trim();
        let username=self.username.read(cx).query().trim();
        let port=valid_port(self.port.read(cx).query())?;
        if alias.is_empty()||host.is_empty()||username.is_empty(){return None;}
        let install_dir=self.install_dir.read(cx).query().trim();
        let optional=|s:&str|if s.is_empty(){Value::Null}else{json!(s)};
        Some(json!({"id":self.selected,"expectedUpdatedAt":self.base.as_ref().map(|v|v["updatedAt"].clone()).unwrap_or(Value::Null),
            "alias":alias,"host":host,"username":username,"port":port,
            "platform":optional(&self.platform),"arch":optional(&self.arch),"authKind":self.auth,"installDir":optional(install_dir)}))
    }
    fn dirty(&self,cx:&App)->bool{
        let Some(base)=self.base.as_ref()else{return true;};
        let Some(draft)=self.draft(cx)else{return true;};
        ["alias","host","username","port","platform","arch","authKind","installDir"].iter().any(|key|draft[*key]!=base[*key])
    }
}
impl Workbench{
    pub(super) fn refresh_remote_hosts(&mut self,cx:&mut Context<Self>){
        self.remote_hosts_operation("list",None,false,cx);
    }
    pub(super) fn start_remote_hosts_polling(&mut self,cx:&mut Context<Self>){
        cx.spawn(async move|owner,cx|loop{
            cx.background_executor().timer(Duration::from_secs(3)).await;
            if owner.update(cx,|view,cx|{
                if view.settings_section.as_deref()==Some("remoteHosts")&&view.remote_hosts_ui.installing()&&!view.remote_hosts_ui.busy{
                    view.remote_hosts_operation("list",None,true,cx);
                }
            }).is_err(){break;}
        }).detach();
    }
    fn remote_hosts_operation(&mut self,operation:&str,request:Option<Value>,poll:bool,cx:&mut Context<Self>){
        if self.remote_hosts_ui.busy{return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{
            self.remote_hosts_ui.status="The Runtime Host is unavailable.".into();cx.notify();return;
        };
        self.remote_hosts_ui.busy=true;
        if !poll{self.remote_hosts_ui.status="Loading...".into();}
        let operation=operation.to_owned();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let (op,result)=cx.background_spawn(async move{
                let result=bridge.remote_hosts(&operation,request.as_ref());
                (operation,result)
            }).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.remote_hosts_ui;
                state.busy=false;
                let plan_next=std::mem::take(&mut state.plan_after_save);
                match result{
                    Ok(value)=>{
                        state.targets=value["targets"].as_array().cloned().unwrap_or_default();
                        state.loaded=true;
                        let id=value["selectedId"].as_str().map(str::to_owned).or_else(||state.selected.clone());
                        let id=id.filter(|id|state.targets.iter().any(|r|r["id"]==*id));
                        let id=if op=="remove"{None}else if op=="list"&&id.is_none()&&!poll{state.targets.first().and_then(|r|r["id"].as_str()).map(str::to_owned)}else{id};
                        if op=="plan"{
                            state.plan=value.get("plan").filter(|v|v.is_object()).cloned();
                        }else if !poll || state.selected_row().is_none_or(|r|r["bootstrapStatus"]!="installing"){
                            state.select(id,cx);
                        }else{
                            state.base=state.selected_row().cloned();
                        }
                        state.status=match op.as_str(){
                            "bootstrap"=>"Remote runtime install started",
                            "plan"=>"Review the plan, then choose Bootstrap to install.",
                            _=>"",
                        }.into();
                        if op=="save"&&plan_next{view.request_remote_host_plan(cx);}
                    }
                    Err(_)=>{state.loaded=false;state.plan=None;state.status="The change was not confirmed. Refresh before trying again.".into();}
                }
                cx.notify();
            });
        }).detach();
    }
    fn remote_hosts_action(&mut self,action:&str,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("remoteHosts")||!self.remote_hosts_ui.loaded||self.remote_hosts_ui.busy{return;}
        let state=&mut self.remote_hosts_ui;
        if action=="cancel"{
            if !state.installing(){return;}
        }else if state.installing(){
            state.status="Cancel or wait for bootstrap before changing this host".into();cx.notify();return;
        }
        // Like Classic, planning and installing save edited settings first.
        let save_first=matches!(action,"plan"|"bootstrap")&&state.dirty(cx);
        if action=="save"||save_first{
            for f in [&state.alias,&state.host,&state.username,&state.port,&state.install_dir]{if !f.update(cx,|i,cx|i.form_action_ready(window,cx)){return;}}
            let Some(draft)=state.draft(cx)else{
                state.status=if valid_port(state.port.read(cx).query()).is_none(){"Port must be between 1 and 65535"}else{"Alias, host, and username are required"}.into();
                cx.notify();return;
            };
            state.plan=None;
            state.plan_after_save=save_first;
            self.remote_hosts_operation("save",Some(draft),false,cx);return;
        }
        // The Host installs only a plan the user has seen.
        if action=="plan"||(action=="bootstrap"&&state.plan.is_none()){
            self.request_remote_host_plan(cx);return;
        }
        let Some(row)=state.selected_row()else{return;};
        let mut request=json!({"id":row["id"],"expectedUpdatedAt":row["updatedAt"]});
        if let Some(plan)=state.plan.clone().filter(|_|action=="bootstrap"){request["plan"]=plan;}
        self.remote_hosts_operation(action,Some(request),false,cx);
    }

    fn request_remote_host_plan(&mut self,cx:&mut Context<Self>){
        let Some(row)=self.remote_hosts_ui.selected_row()else{return;};
        let request=json!({"id":row["id"],"expectedUpdatedAt":row["updatedAt"]});
        self.remote_hosts_operation("plan",Some(request),false,cx);
    }
}

/// An empty port means the SSH default, as in Classic.
fn valid_port(text:&str)->Option<u16>{
    let text=text.trim();
    if text.is_empty(){return Some(22);}
    text.parse().ok().filter(|port|*port>0)
}
