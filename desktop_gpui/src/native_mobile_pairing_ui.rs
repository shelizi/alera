//! Classic local mobile connection and one-time pairing controls.
use super::*;
use alera_gpui_desktop::mobile_pairing::PairingGrant;

pub(super) struct MobilePairingUi {
    pub mode:String,
    pub netbird:String,
    pub host:Entity<QuickOpenInput>,
    pub port:Entity<QuickOpenInput>,
    pub name:Entity<QuickOpenInput>,
    pub endpoint:Entity<QuickOpenInput>,
    pub minutes:Entity<QuickOpenInput>,
    pub grant:Option<PairingGrant>,
    pub generation:u64,
}

impl MobilePairingUi{
    pub(super) fn new(cx:&mut Context<Workbench>)->Self{
        fn input(cx:&mut Context<Workbench>,hint:&str)->Entity<QuickOpenInput>{
            let field=cx.new(|cx|QuickOpenInput::with_placeholder(hint,cx));
            cx.observe(&field,|_,_,cx|cx.notify()).detach();
            field
        }
        let host=input(cx,"127.0.0.1");
        let port=input(cx,"6768");
        let name=input(cx,"My Phone");
        let endpoint=input(cx,"wss://host-or-vpn-name:6768");
        let minutes=input(cx,"10");
        minutes.update(cx,|input,cx|input.set_query("10",cx));
        Self{mode:"loopback".into(),netbird:"ip".into(),host,port,name,endpoint,minutes,grant:None,generation:0}
    }
    pub(super) fn seed(&mut self,value:&Value,cx:&mut Context<Workbench>){
        let gateway=&value["gateway"];
        let host=gateway["bindHost"].as_str().unwrap_or("");
        let mode=gateway["endpointMode"].as_str().unwrap_or("loopback");
        self.mode=if mode=="loopback" && host!="127.0.0.1" && host!="::1" && host!="localhost" {"manual"}else{mode}.into();
        self.netbird=gateway["netbirdEndpoint"].as_str().unwrap_or("ip").into();
        self.host.update(cx,|input,cx|input.set_query(host,cx));
        self.port.update(cx,|input,cx|input.set_query(&gateway["port"].to_string(),cx));
        let hint=format!("wss://host-or-vpn-name:{}",gateway["port"]);
        self.endpoint.update(cx,|input,cx|input.set_placeholder(hint,cx));
    }
    pub(super) fn close(&mut self){
        self.grant=None;
        self.generation=self.generation.wrapping_add(1);
    }
}

impl Workbench {
    pub(crate) fn leave_mobile_pairing_settings(&mut self){
        self.account_mobile_ui.pairing.close();
        self.account_mobile_ui.clear_drafts();
    }

    pub(super) fn configure_mobile_gateway(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("mobileDevices")||self.account_mobile_ui.busy{return;}
        let state=&mut self.account_mobile_ui;
        for field in [&state.pairing.host,&state.pairing.port]{
            if !field.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        }
        let host=state.pairing.host.read(cx).query().trim().to_owned();
        let port=state.pairing.port.read(cx).query().trim().parse::<u16>().ok().filter(|p|*p>0);
        let Some(port)=port else{state.status="Enter a port between 1 and 65535.".into();self.show_mobile_error(cx);return;};
        let mode=state.pairing.mode.clone();
        let netbird=state.pairing.netbird.clone();
        if (mode=="lan" && !host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip|ip.is_private()))
            || (mode=="manual" && !host.parse::<std::net::IpAddr>().is_ok_and(|ip|!ip.is_unspecified()&&!ip.is_multicast())){
            state.status="Enter a valid IP address of this computer.".into();self.show_mobile_error(cx);return;
        }
        self.apply_mobile_gateway(mode,host,port,netbird,cx);
    }

    /// Saves one reviewed gateway configuration. The Host refuses it when its
    /// settings changed after this page read them.
    pub(super) fn apply_mobile_gateway(&mut self,mode:String,host:String,port:u16,netbird:String,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("mobileDevices")||self.account_mobile_ui.busy{return;}
        self.invalidate_mobile_devices_poll();
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        let state=&mut self.account_mobile_ui;
        let Some(snapshot)=state.mobile.clone()else{return;};
        state.clear_drafts();
        state.pairing.close();
        state.busy=true;
        state.status="Applying...".into();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.local_mobile_gateway_configure(&snapshot["gateway"],&mode,&host,port,&netbird)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.account_mobile_ui;
                state.busy=false;
                match result{
                    Ok(value)=>{state.install_mobile(value,cx);state.status.clear();}
                    Err(_)=>{
                        state.mobile=None;
                        state.status="The change was not confirmed. Refresh before trying again.".into();
                        view.show_mobile_error(cx);
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn create_mobile_pairing(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("mobileDevices")||self.account_mobile_ui.busy{return;}
        self.invalidate_mobile_devices_poll();
        let state=&mut self.account_mobile_ui;
        let Some(snapshot)=state.mobile.clone()else{return;};
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        let p=&mut state.pairing;
        for field in [&p.name,&p.endpoint,&p.minutes]{if !field.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}}
        let name=p.name.read(cx).query().trim().to_owned();
        let endpoint=if matches!(snapshot["gateway"]["endpointMode"].as_str(),Some("lan"|"tailscale"|"netbird")){String::new()}else{p.endpoint.read(cx).query().trim().to_owned()};
        let Some(minutes)=p.minutes.read(cx).query().trim().parse::<u16>().ok().filter(|m|(1..=60).contains(m))else{state.status="Choose an expiry from 1 to 60 minutes.".into();self.show_mobile_error(cx);return;};
        if endpoint.is_empty()&&matches!(snapshot["gateway"]["bindHost"].as_str(),Some("0.0.0.0"|"::"|"[::]")){
            state.status="Wildcard bind hosts require an explicit wss:// endpoint to create an offer".into();self.show_mobile_error(cx);return;
        }
        p.close();
        let generation=p.generation;
        state.busy=true;
        state.status="Generating...".into();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let (result,mobile)=cx.background_spawn(async move{
                let result=bridge.local_mobile_pairing_create(&snapshot["gateway"],&name,&endpoint,minutes).and_then(PairingGrant::from_wire);
                let mobile=bridge.local_mobile_status();
                (result,mobile)
            }).await;
            let show=owner.update(cx,|view,cx|{
                let state=&mut view.account_mobile_ui;
                state.busy=false;
                if let Ok(mobile)=mobile{state.install_mobile(mobile,cx);}else{state.mobile=None;}
                if state.pairing.generation!=generation || view.settings_section.as_deref()!=Some("mobileDevices"){cx.notify();return false;}
                match result{
                    Ok(grant)=>{state.pairing.grant=Some(grant);state.status.clear();}
                    Err(_)=>{
                        state.status="No pairing code was created. Check the endpoint and the active offers, then try again.".into();
                        view.show_mobile_error(cx);
                    }
                }
                cx.notify();
                view.account_mobile_ui.pairing.grant.is_some()
            }).unwrap_or(false);
            if show {
                loop{
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if !owner.update(cx,|view,cx|{
                        let p=&mut view.account_mobile_ui.pairing;
                        if p.generation!=generation||p.grant.is_none(){return false;}
                        if p.grant.as_ref().is_some_and(|grant|grant.payload().is_none()){
                            p.close();
                            let message=tr(view.settings_menu_locale,"Offer expired - generate a new one");
                            view.show_toast(ToastTone::Info,message,cx);
                            cx.notify();return false;
                        }
                        cx.notify();true
                    }).unwrap_or(false){break;}
                }
            }
        }).detach();
    }
}
