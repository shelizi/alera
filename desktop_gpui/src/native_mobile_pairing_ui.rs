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
        let host=input(cx,"Local IPv4 address");
        let port=input(cx,"6768");
        let name=input(cx,"Optional device name");
        let endpoint=input(cx,"Optional ws:// or wss:// endpoint");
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

    fn configure_mobile_gateway(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("mobileDevices")||self.account_mobile_ui.busy{return;}
        let state=&mut self.account_mobile_ui;
        let Some(snapshot)=state.mobile.clone()else{return;};
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        for field in [&state.pairing.host,&state.pairing.port]{
            if !field.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
        }
        let host=state.pairing.host.read(cx).query().trim().to_owned();
        let port=state.pairing.port.read(cx).query().trim().parse::<u16>().ok().filter(|p|*p>0);
        let Some(port)=port else{state.status="Enter a port between 1 and 65535.".into();cx.notify();return;};
        let mode=state.pairing.mode.clone();
        let netbird=state.pairing.netbird.clone();
        if (mode=="lan" && !host.parse::<std::net::Ipv4Addr>().is_ok_and(|ip|ip.is_private()))
            || (mode=="manual" && !host.parse::<std::net::IpAddr>().is_ok_and(|ip|!ip.is_unspecified()&&!ip.is_multicast())){
            state.status="Select a valid local interface address.".into();cx.notify();return;
        }
        let key=("gateway-configure".into(),serde_json::json!([mode,host,port,netbird]).to_string());
        if state.pending.as_ref()!=Some(&key){
            state.pending=Some(key);
            state.status="Applying changes can disconnect phones. Review the selected mode, address and port, then confirm.".into();
            cx.notify();return;
        }
        state.clear_drafts();
        state.pairing.close();
        state.busy=true;
        state.status="Applying mobile gateway configuration…".into();
        cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.local_mobile_gateway_configure(&snapshot["gateway"],&mode,&host,port,&netbird)}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.account_mobile_ui;
                state.busy=false;
                match result{
                    Ok(value)=>{state.install_mobile(value,cx);state.status="Gateway configuration confirmed by Runtime Host.".into();}
                    Err(_)=>{state.mobile=None;state.status="Gateway configuration not confirmed. Refresh before retrying.".into();}
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_mobile_gateway_draft(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.account_mobile_ui;
        let p=&state.pairing;
        let ready=!state.busy&&state.mobile.is_some();
        let mut controls=div().flex().flex_col().gap_2()
            .child(div().text_xs().text_color(rgb(MUTED)).child("Connection mode"))
            .child(div().flex().flex_wrap().gap_1().children([
                ("loopback","This Device"),("lan","LAN"),("tailscale","Tailscale"),("netbird","NetBird"),("manual","Manual")
            ].into_iter().map(|(mode,label)|{
                native_components::compact_action(format!("gateway-mode-{mode}"),if p.mode==mode{format!("{label} ✓")}else{label.into()},ready&&p.mode!=mode)
                    .on_click(cx.listener(move|view,_,_,cx|{
                        if view.account_mobile_ui.busy{return;}
                        view.account_mobile_ui.pending=None;
                        view.account_mobile_ui.pairing.mode=mode.into();
                        cx.notify();
                    }))
            })));
        if p.mode=="lan"||p.mode=="manual"{
            controls=controls.child(div().text_xs().text_color(rgb(MUTED)).child(if p.mode=="lan"{"LAN IPv4 (private, assigned to this computer)"}else{"Bind IP"}))
                .child(p.host.clone());
            if p.mode=="lan"{
                let addresses=state.mobile.as_ref().and_then(|v|v["lanAddresses"].as_array()).map(Vec::as_slice).unwrap_or_default();
                controls=controls.child(div().flex().flex_wrap().gap_1().children(addresses.iter().filter_map(Value::as_str).map(|address|{
                    let address=address.to_owned();
                    native_components::compact_action(format!("lan-ip-{address}"),address.clone(),ready)
                        .on_click(cx.listener(move|view,_,_,cx|{
                            view.account_mobile_ui.pending=None;
                            view.account_mobile_ui.pairing.host.update(cx,|field,cx|field.set_query(&address,cx));
                            cx.notify();
                        }))
                }))).child(div().text_xs().text_color(rgb(MUTED)).child("LAN uses Host-managed TLS. Only allow the selected private subnet through the firewall."));
            }
        }
        if p.mode=="netbird"{
            controls=controls.child(div().text_xs().text_color(rgb(MUTED)).child("NetBird advertised endpoint"))
                .child(div().flex().gap_1().children([("ip","IP"),("dns","DNS"),("interface","Interface")].into_iter().map(|(mode,label)|{
                    native_components::compact_action(format!("netbird-mode-{mode}"),if p.netbird==mode{format!("{label} ✓")}else{label.into()},ready&&p.netbird!=mode)
                        .on_click(cx.listener(move|view,_,_,cx|{view.account_mobile_ui.pending=None;view.account_mobile_ui.pairing.netbird=mode.into();cx.notify();}))
                })));
        }
        controls.child(div().text_xs().text_color(rgb(MUTED)).child("Gateway port"))
            .child(p.port.clone())
            .child(native_components::compact_action("apply-mobile-gateway",if state.pending.as_ref().is_some_and(|(a,_)|a=="gateway-configure"){"Confirm Apply"}else{"Apply"},ready)
                .on_click(cx.listener(|view,_,window,cx|view.configure_mobile_gateway(window,cx))))
            .into_any_element()
    }

    fn create_mobile_pairing(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.settings_section.as_deref()!=Some("mobileDevices")||self.account_mobile_ui.busy{return;}
        let state=&mut self.account_mobile_ui;
        let Some(snapshot)=state.mobile.clone()else{return;};
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        let p=&mut state.pairing;
        for field in [&p.name,&p.endpoint,&p.minutes]{if !field.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}}
        let name=p.name.read(cx).query().trim().to_owned();
        let endpoint=if matches!(snapshot["gateway"]["endpointMode"].as_str(),Some("lan"|"tailscale"|"netbird")){String::new()}else{p.endpoint.read(cx).query().trim().to_owned()};
        let Some(minutes)=p.minutes.read(cx).query().trim().parse::<u16>().ok().filter(|m|(1..=60).contains(m))else{state.status="Choose expiry from 1 to 60 minutes.".into();cx.notify();return;};
        p.close();
        let generation=p.generation;
        state.busy=true;
        state.status="Generating one-time pairing offer…".into();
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
                    Ok(grant)=>{state.pairing.grant=Some(grant);state.status="Scan with Alera Mobile. Keep the pairing QR private.".into();}
                    Err(_)=>{state.status="Pairing grant unavailable. Refresh active offers before retrying.".into();}
                }
                cx.notify();
                state.pairing.grant.is_some()
            }).unwrap_or(false);
            if show {
                loop{
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if !owner.update(cx,|view,cx|{
                        let p=&mut view.account_mobile_ui.pairing;
                        if p.generation!=generation||p.grant.is_none(){return false;}
                        if p.grant.as_ref().is_some_and(|grant|grant.payload().is_none()){
                            p.close();view.account_mobile_ui.status="Pairing offer expired.".into();cx.notify();return false;
                        }
                        cx.notify();true
                    }).unwrap_or(false){break;}
                }
            }
        }).detach();
    }

    pub(super) fn render_mobile_pairing(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.account_mobile_ui;
        let p=&state.pairing;
        let ready=state.mobile.is_some()&&!state.busy;
        let overlay=state.mobile.as_ref().is_some_and(|v|matches!(v["gateway"]["endpointMode"].as_str(),Some("lan"|"tailscale"|"netbird")));
        let mut panel=div().flex().flex_col().gap_2()
            .child(div().text_xs().text_color(rgb(MUTED)).child("Generate a one-time QR for Alera Mobile. This enables the local gateway if disabled."));
        if let Some(grant)=p.grant.as_ref().filter(|g|g.payload().is_some()){
            let step=(320/(grant.width+8)).max(2) as f32;
            let size=(grant.width+8) as f32*step;
            let qr=div().relative().w(px(size)).h(px(size)).flex_shrink_0().bg(rgb(0xffffff))
                .children(grant.dark_runs.iter().enumerate().flat_map(|(y,runs)|runs.iter().map(move |&(x,len)|{
                    div().absolute().left(px((x+4) as f32*step)).top(px((y+4) as f32*step))
                        .w(px(len as f32*step)).h(px(step)).bg(rgb(0x000000))
                })));
            let seconds=grant.remaining_seconds();
            let id=grant.id.clone();
            panel=panel.child(div().flex().justify_center().child(qr))
                .child(div().text_sm().child(grant.endpoint.clone()))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!("Expires in {}m {:02}s",seconds/60,seconds%60)))
                .child(div().flex().flex_wrap().gap_2()
                    .child(native_components::compact_action("copy-pairing-json","Copy Pairing JSON",true)
                        .on_click(cx.listener(|view,_,_,cx|{
                            if let Some(payload)=view.account_mobile_ui.pairing.grant.as_ref().and_then(PairingGrant::payload){
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(payload.to_owned()));
                            }
                        })))
                    .child(self.mobile_action_button("cancel",&id,"Cancel Offer",cx))
                    .child(native_components::compact_action("close-pairing-qr","Close QR",true)
                        .on_click(cx.listener(|view,_,_,cx|{view.account_mobile_ui.pairing.close();cx.notify();}))));
        }else{
            if !overlay{panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Endpoint (optional)")).child(p.endpoint.clone());}
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Device name (optional)")).child(p.name.clone())
                .child(div().text_xs().text_color(rgb(MUTED)).child("Expires in minutes (1–60)")).child(p.minutes.clone())
                .child(native_components::compact_action("generate-pairing-qr",if state.busy{"Working…"}else{"Generate Pairing QR"},ready)
                    .on_click(cx.listener(|view,_,window,cx|view.create_mobile_pairing(window,cx))));
        }
        panel.into_any_element()
    }
}
