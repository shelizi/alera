//! SSH target management uses Classic's catalog and bootstrap RPCs.
use super::*;
use serde_json::{json,Value};

pub(super) struct RemoteHostsUi{
    targets:Vec<Value>,
    loaded:bool,
    selected:Option<String>,
    base:Option<Value>,
    plan:Option<Value>,
    busy:bool,
    pending:Option<String>,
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
        Self{targets:Vec::new(),loaded:false,selected:None,base:None,plan:None,busy:false,pending:None,status:String::new(),
            alias:input(cx,"Alias"),host:input(cx,"Host / IP"),username:input(cx,"Username"),port,install_dir:input(cx,"Default per platform"),
            platform:String::new(),arch:String::new(),auth:"agent".into()}
    }
    fn select(&mut self,id:Option<String>,cx:&mut Context<Workbench>){
        let row=id.as_ref().and_then(|id|self.targets.iter().find(|r|r["id"]==*id)).cloned();
        self.selected=row.as_ref().and_then(|r|r["id"].as_str()).map(str::to_owned);
        self.base=row;
        self.plan=None;self.pending=None;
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
        let port=self.port.read(cx).query().trim().parse::<u16>().ok().filter(|p|*p>0)?;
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
            self.remote_hosts_ui.status="Runtime Host unavailable.".into();cx.notify();return;
        };
        self.remote_hosts_ui.busy=true;
        if !poll{self.remote_hosts_ui.status="Contacting Runtime Host…".into();}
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
                match result{
                    Ok(value)=>{
                        state.targets=value["targets"].as_array().cloned().unwrap_or_default();
                        state.loaded=true;
                        let id=value["selectedId"].as_str().map(str::to_owned).or_else(||state.selected.clone());
                        let id=id.filter(|id|state.targets.iter().any(|r|r["id"]==*id));
                        let id=if op=="remove"{None}else if op=="list"&&id.is_none()&&!poll{state.targets.first().and_then(|r|r["id"].as_str()).map(str::to_owned)}else{id};
                        if op=="plan"{
                            state.plan=value.get("plan").filter(|v|v.is_object()).cloned();
                            state.pending=None;
                        }else if !poll || state.selected_row().is_none_or(|r|r["bootstrapStatus"]!="installing"){
                            state.select(id,cx);
                        }else{
                            state.base=state.selected_row().cloned();
                        }
                        state.status=match op.as_str(){"bootstrap"=>"Bootstrap submitted to Host.","cancel"=>"Cancellation requested.","save"=>"Host settings saved.","remove"=>"Target removed. Remote files were not deleted.","plan"=>"Review the signed runtime installation plan.",_=>"Remote hosts loaded."}.into();
                    }
                    Err(_)=>{state.loaded=false;state.plan=None;state.pending=None;state.status="Operation not confirmed. Refresh before retrying; see Host logs for details.".into();}
                }
                cx.notify();
            });
        }).detach();
    }
    fn remote_hosts_action(&mut self,action:&str,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("remoteHosts")||!self.remote_hosts_ui.loaded||self.remote_hosts_ui.busy{return;}
        let state=&mut self.remote_hosts_ui;
        if action=="save"{
            if state.installing(){return;}
            for f in [&state.alias,&state.host,&state.username,&state.port,&state.install_dir]{if !f.update(cx,|i,cx|i.form_action_ready(window,cx)){return;}}
            let Some(draft)=state.draft(cx)else{state.status="Alias, host, username and valid port are required.".into();cx.notify();return;};
            state.plan=None;state.pending=None;
            self.remote_hosts_operation(action,Some(draft),false,cx);return;
        }
        let Some(row)=state.selected_row().cloned()else{return;};
        if action=="cancel" {
            if !state.installing(){return;}
        }else if state.installing(){return;}
        if matches!(action,"plan"|"bootstrap")&&state.dirty(cx){
            state.status="Save your edited host settings before planning or installing.".into();cx.notify();return;
        }
        let mut request=json!({"id":row["id"],"expectedUpdatedAt":row["updatedAt"]});
        if action=="bootstrap"{
            let Some(plan)=state.plan.clone()else{return;};
            request["plan"]=plan;
        }
        if matches!(action,"remove"|"bootstrap"|"cancel")&&state.pending.as_deref()!=Some(action){
            state.pending=Some(action.into());state.status=format!("Review and confirm {action} for the selected host.");cx.notify();return;
        }
        state.pending=None;
        self.remote_hosts_operation(action,Some(request),false,cx);
    }

    pub(super) fn render_remote_hosts(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.remote_hosts_ui;
        let ready=state.loaded&&!state.busy;
        let editable=ready&&!state.installing();
        let mut master=div().flex().flex_col().gap_1().min_w_0()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child("SSH Targets"))
                .child(native_components::compact_action("remote-host-new","New Host",ready)
                    .on_click(cx.listener(|view,_,_,cx|{view.remote_hosts_ui.select(None,cx);cx.notify();})))
                .child(native_components::compact_action("remote-host-refresh","Refresh",!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_remote_hosts(cx)))));
        if state.loaded&&state.targets.is_empty(){master=master.child(div().text_xs().text_color(rgb(MUTED)).child("No remote hosts. Add an SSH target to bootstrap a runtime."));}
        for row in &state.targets{
            let Some(id)=row["id"].as_str().map(str::to_owned)else{continue;};
            let label=format!("{} · {}:{} · {}",row["alias"].as_str().unwrap_or("Host"),row["host"].as_str().unwrap_or("?"),row["port"],row["bootstrapStatus"].as_str().unwrap_or("Unknown"));
            master=master.child(native_components::compact_action(format!("remote-host-{id}"),if state.selected.as_deref()==Some(id.as_str()){format!("✓ {label}")}else{label},ready)
                .on_click(cx.listener(move|view,_,_,cx|{view.remote_hosts_ui.select(Some(id.clone()),cx);cx.notify();})));
        }
        let mut detail=div().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(BORDER))
            .child(div().text_sm().child("Connection"));
        for (label,input) in [("Alias",&state.alias),("Host",&state.host),("Username",&state.username),("Port",&state.port)]{
            detail=detail.child(div().text_xs().text_color(rgb(MUTED)).child(label)).child(input.clone());
        }
        let mut auth=div().flex().flex_wrap().gap_1();
        for (value,label) in [("agent","Agent"),("key","Key"),("password","Password (legacy only)")]{
            auth=auth.child(native_components::compact_action(format!("remote-auth-{value}"),if state.auth==value{format!("{label} ✓")}else{label.into()},editable&&value!="password"&&state.auth!=value)
                .on_click(cx.listener(move|view,_,_,cx|{view.remote_hosts_ui.auth=value.into();view.remote_hosts_ui.plan=None;view.remote_hosts_ui.pending=None;cx.notify();})));
        }
        detail=detail.child(div().text_xs().text_color(rgb(MUTED)).child("Authentication")).child(auth)
            .child(div().text_sm().child("Runtime Bootstrap"));
        for (kind,choices,current) in [("platform",vec![("","Auto"),("windows","Windows"),("linux","Linux"),("macos","macOS")],state.platform.as_str()),("arch",vec![("","Auto"),("x64","x64"),("arm64","arm64")],state.arch.as_str())]{
            detail=detail.child(div().text_xs().text_color(rgb(MUTED)).child(if kind=="platform"{"Platform"}else{"Architecture"}))
                .child(div().flex().flex_wrap().gap_1().children(choices.into_iter().map(|(value,label)|{
                    native_components::compact_action(format!("remote-{kind}-{value}"),if current==value{format!("{label} ✓")}else{label.into()},editable&&current!=value)
                        .on_click(cx.listener(move|view,_,_,cx|{
                            let state=&mut view.remote_hosts_ui;if kind=="platform"{state.platform=value.into();}else{state.arch=value.into();}
                            state.plan=None;state.pending=None;cx.notify();
                        }))
                })));
        }
        detail=detail.child(div().text_xs().text_color(rgb(MUTED)).child("Install Directory")).child(state.install_dir.clone());
        let selected=state.selected_row().is_some();
        let can_plan=editable&&selected&&state.auth!="password";
        for (action,label,enabled) in [("save","Save",editable),("plan","Plan",can_plan),("bootstrap","Bootstrap",can_plan&&state.plan.is_some()),("cancel","Cancel Bootstrap",ready&&state.installing()),("remove","Remove",editable&&selected)]{
            let caption=if state.pending.as_deref()==Some(action){format!("Confirm {label}")}else{label.to_owned()};
            detail=detail.child(native_components::compact_action(format!("remote-{action}"),caption,enabled)
                .on_click(cx.listener(move|view,_,window,cx|view.remote_hosts_action(action,window,cx))));
        }
        if state.pending.is_some(){
            detail=detail.child(native_components::compact_action("remote-cancel-confirm","Cancel confirmation",ready)
                .on_click(cx.listener(|view,_,_,cx|{view.remote_hosts_ui.pending=None;cx.notify();})));
        }
        if let Some(plan)=state.plan.as_ref(){
            detail=detail.child(div().text_sm().child(format!("{} · {} / {} · {}",plan["channel"].as_str().unwrap_or("?"),plan["platform"].as_str().unwrap_or("?"),plan["arch"].as_str().unwrap_or("?"),plan["trust"].as_str().unwrap_or("?"))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!("Install directory: {}",plan["installDir"].as_str().unwrap_or("?"))));
            for step in plan["steps"].as_array().into_iter().flatten().filter_map(Value::as_str){detail=detail.child(div().text_xs().child(step.to_owned()));}
        }
        if let Some(row)=state.selected_row(){
            detail=detail.child(div().text_xs().text_color(rgb(MUTED)).child(format!("Status: {} · Runtime: {}",row["bootstrapStatus"].as_str().unwrap_or("?"),row["runtimeVersion"].as_str().unwrap_or("Not installed"))));
        }
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_3().child(master).child(detail)
            .child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone())).into_any_element()
    }
}
