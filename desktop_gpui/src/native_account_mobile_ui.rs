//! Local account and mobile companion controls, using the existing Host.
use super::*;
use serde_json::Value;
#[path = "native_mobile_pairing_ui.rs"]
mod pairing_ui;

pub(super) struct AccountMobileUi {
    pairing: pairing_ui::MobilePairingUi,
    account: Option<Value>,
    mobile: Option<Value>,
    busy: bool,
    status: String,
    pending: Option<(String,String)>,
    rename_id: Option<String>,
    rename_input: Entity<QuickOpenInput>,
}

impl AccountMobileUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let rename_input = cx.new(|cx| QuickOpenInput::with_placeholder("Device name", cx));
        cx.observe(&rename_input, |_,_,cx|cx.notify()).detach();
        Self {account:None,mobile:None,busy:false,status:String::new(),pending:None,rename_id:None,rename_input,pairing:pairing_ui::MobilePairingUi::new(cx)}
    }

    fn install_mobile(&mut self,value:Value,cx:&mut Context<Workbench>){
        self.pairing.seed(&value,cx);
        self.mobile=Some(value);
    }

    fn clear_drafts(&mut self) {
        self.pending = None;
        self.rename_id = None;
    }
}

impl Workbench {
    pub(super) fn refresh_account_mobile(&mut self, account: bool, cx: &mut Context<Self>) {
        if self.account_mobile_ui.busy { return; }
        self.account_mobile_ui.clear_drafts();
        self.account_mobile_ui.pairing.close();
        // Failed Host discovery must not leave an older snapshot visible.
        if account { self.account_mobile_ui.account = None; } else { self.account_mobile_ui.mobile = None; }
        let Some(bridge) = self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok()) else {
            self.account_mobile_ui.status = "Local Runtime Host unavailable.".into();
            cx.notify();
            return;
        };
        self.account_mobile_ui.busy = true;
        self.account_mobile_ui.status = "Reading local Host settings…".into();
        cx.notify();
        cx.spawn(async move |owner,cx| {
            let result = cx.background_spawn(async move {
                if account { bridge.account_local_status() } else { bridge.local_mobile_status() }
            }).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.account_mobile_ui;
                state.busy=false;
                match result {
                    Ok(value)=>{
                        if account {state.account=Some(value);}else{state.install_mobile(value,cx);}
                        state.status="Local Host settings loaded.".into();
                    }
                    Err(_)=>state.status="Could not read local Host settings; refresh and retry.".into(),
                }
                cx.notify();
            });
        }).detach();
    }

    fn run_mobile_change(&mut self, action: String, id: String, name: Option<String>, cx: &mut Context<Self>) {
        if self.settings_section.as_deref()!=Some("mobileDevices") || self.account_mobile_ui.busy {return;}
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{return;};
        let Some(snapshot)=self.account_mobile_ui.mobile.clone()else{return;};
        // All disruptive actions require a second click for the exact target.
        if action!="rename" {
            let key=(action.clone(),id.clone());
            if self.account_mobile_ui.pending.as_ref()!=Some(&key) {
                self.account_mobile_ui.pending=Some(key);
                self.account_mobile_ui.rename_id=None;
                self.account_mobile_ui.status="Review the selected operation and click Confirm. Cancel leaves it unchanged.".into();
                cx.notify();
                return;
            }
        }
        self.account_mobile_ui.clear_drafts();
        self.account_mobile_ui.pairing.close();
        self.account_mobile_ui.busy=true;
        self.account_mobile_ui.status="Applying local Host change…".into();
        cx.notify();
        cx.spawn(async move |owner,cx|{
            let result=cx.background_spawn(async move{
                if action=="gateway" {
                    bridge.local_mobile_gateway_set(&snapshot["gateway"],id=="enable")
                } else {
                    bridge.local_mobile_device_action(&action,&id,name.as_deref())
                }
            }).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.account_mobile_ui;
                state.busy=false;
                match result{
                    Ok(snapshot)=>{state.install_mobile(snapshot,cx);state.status="Change confirmed by Runtime Host.".into();}
                    Err(_)=>{state.mobile=None;state.status="Change not confirmed. Refresh before retrying.".into();}
                }
                cx.notify();
            });
        }).detach();
    }

    fn mobile_action_button(&self,action:&str,id:&str,label:&str,cx:&mut Context<Self>)->impl IntoElement {
        let action=action.to_owned();
        let id=id.to_owned();
        let confirmed=self.account_mobile_ui.pending.as_ref().is_some_and(|(a,i)|a==&action&&i==&id);
        let caption=if confirmed{format!("Confirm {label}")}else{label.to_owned()};
        native_components::compact_action(format!("mobile-{action}-{id}"),caption,!self.account_mobile_ui.busy)
            .on_click(cx.listener(move |view,_,_,cx|view.run_mobile_change(action.clone(),id.clone(),None,cx)))
    }

    fn render_connected_relay_devices(&self, snapshot: &Value, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut section = div().pt_3().border_t_1().border_color(rgb(BORDER))
            .flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(locale, "Connected Remote Devices")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                locale, "Refresh to check current relay connections. Remote access is managed separately.",
            )));
        match snapshot["connectedRelayDevices"].as_array() {
            None => {
                section = section.child(div().text_xs().text_color(rgb(MUTED))
                    .child(tr(locale, "Remote device status unavailable.")));
            }
            Some(devices) if devices.is_empty() => {
                section = section.child(div().text_xs().text_color(rgb(MUTED))
                    .child(tr(locale, "No connected remote devices.")));
            }
            Some(devices) => {
                for device in devices {
                    let Some(name) = device["displayName"].as_str() else { continue; };
                    let timestamp = |key: &str| {
                        device[key].as_str()
                            .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
                            .map(|value| value.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S %:z").to_string())
                            .unwrap_or_else(|| tr(locale, "Unknown"))
                    };
                    section = section.child(div().p_2().border_b_1().border_color(rgb(BORDER))
                        .flex().flex_col().gap_1()
                        .child(div().text_sm().child(name.to_owned()))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(
                            format!("{}: {}", tr(locale, "Connected at"), timestamp("connectedAt"))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(
                            format!("{}: {}", tr(locale, "Last seen"), timestamp("lastSeenAt")))));
                }
            }
        }
        // Relay peers have no local rename/revoke/delete action.
        section.child(native_components::compact_action(
            "mobile-relay-refresh", tr(locale, "Refresh"), !self.account_mobile_ui.busy,
        ).on_click(cx.listener(|view,_,_,cx|view.refresh_account_mobile(false,cx))))
            .into_any_element()
    }

    pub(super) fn render_account_mobile_row(&self,title:&str,cx:&mut Context<Self>)->gpui::AnyElement {
        let state=&self.account_mobile_ui;
        let account=self.settings_section.as_deref()==Some("account");
        let mut panel=div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(self.settings_menu_locale,title)));
        if account {
            match title {
                "Account"=>{
                    let text=match state.account.as_ref(){
                        Some(value) if value["identity"].is_null()=>"No locally saved Alera account.".to_owned(),
                        Some(value)=>{
                            let identity=&value["identity"];
                            let providers=identity["providers"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                            format!("Saved identity: {} · {}\nRuntime: {}",identity["email"].as_str().unwrap_or("Unknown"),providers,identity["runtimeId"].as_str().unwrap_or("Unknown"))
                        }
                        None=>"Local account status not loaded.".into(),
                    };
                    panel=panel.child(div().text_sm().child(text))
                        .child(div().text_xs().text_color(rgb(MUTED)).child("Official cloud sign-in is disabled in this privacy portable build. Configure your own account under Private Cloud Server. Local features do not require an account."))
                        .child(native_components::compact_action("account-local-refresh","Refresh",!state.busy)
                            .on_click(cx.listener(|view,_,_,cx|view.refresh_account_mobile(true,cx))));
                }
                "Mobile Push"=>{
                    panel=panel.child(div().text_sm().child("Cloud delivery: Disabled"))
                        .child(div().text_xs().text_color(rgb(MUTED)).child("The Host prohibits enabling cloud push. Saved event preferences do not activate delivery."));
                    if let Some(value)=state.account.as_ref(){
                        for (key,label) in [("attention","Attention Required"),("done","Agent Finished"),("terminalExit","Terminal Ended")]{
                            panel=panel.child(div().flex().justify_between().gap_2().child(label)
                                .child(div().text_xs().text_color(rgb(MUTED)).child(if value["push"][key]==true{"On (inactive)"}else{"Off"})));
                        }
                    }
                }
                _=>{
                    panel=panel.child(div().text_sm().child("Runtime ownership transfer unavailable"))
                        .child(div().text_xs().text_color(rgb(MUTED)).child("Cloud ownership transfer and permanent cloud account deletion are disabled by the Host. Local device access is managed under Mobile Devices."));
                }
            }
        } else if title=="Link A Device" {
            panel=panel.child(self.render_mobile_pairing(cx));
        } else if let Some(snapshot)=state.mobile.as_ref(){
            match title {
                "Mobile Gateway"=>{
                    let gateway=&snapshot["gateway"];
                    let enabled=gateway["enabled"]==true;
                    panel=panel.child(div().text_sm().child(format!("{} · {}:{} · {}",if snapshot["gatewayRunning"]==true{"Running"}else{"Stopped"},gateway["bindHost"].as_str().unwrap_or("?"),gateway["port"],gateway["endpointMode"].as_str().unwrap_or("?"))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child("Configure the local gateway. Applying changes may disconnect phones. Private relay is managed under Account."))
                        .child(self.render_mobile_gateway_draft(cx))
                        .child(self.mobile_action_button("gateway",if enabled{"disable"}else{"enable"},if enabled{"Disable"}else{"Enable"},cx))
                        .child(native_components::compact_action("mobile-local-refresh","Refresh",!state.busy)
                            .on_click(cx.listener(|view,_,_,cx|view.refresh_account_mobile(false,cx))));
                }
                "Active Pairing Offers"=>{
                    let offers=snapshot["activePairings"].as_array().map(Vec::as_slice).unwrap_or_default();
                    if offers.is_empty(){panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("No active pairing offers."));}
                    for offer in offers{
                        let Some(id)=offer["id"].as_str()else{continue;};
                        let label=offer["expectedDeviceName"].as_str().unwrap_or("Unnamed device");
                        panel=panel.child(div().p_2().border_b_1().border_color(rgb(BORDER)).flex().flex_col().gap_1()
                            .child(div().text_sm().child(label.to_owned()))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} · Expires {}",offer["endpoint"].as_str().unwrap_or(""),offer["expiresAt"].as_str().unwrap_or(""))))
                            .child(self.mobile_action_button("cancel",id,"Cancel Offer",cx)));
                    }
                }
                "Paired Devices"=>{
                    let devices=snapshot["devices"].as_array().map(Vec::as_slice).unwrap_or_default();
                    if devices.is_empty(){panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("No paired devices."));}
                    for device in devices{
                        let Some(id)=device["id"].as_str().map(str::to_owned)else{continue;};
                        let name=device["displayName"].as_str().unwrap_or("Device").to_owned();
                        let revoked=!device["revokedAt"].is_null();
                        let mut entry=div().p_2().border_b_1().border_color(rgb(BORDER)).flex().flex_col().gap_2()
                            .child(div().text_sm().child(name.clone()))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} · {} · Last seen {}",if revoked{"Revoked"}else{"Paired"},device["permission"].as_str().unwrap_or("?"),device["lastSeenAt"].as_str().unwrap_or("Never"))));
                        if revoked{entry=entry.child(self.mobile_action_button("delete",&id,"Delete",cx));}
                        else{
                            let edit_id=id.clone();
                            entry=entry.child(div().flex().gap_2()
                                .child(native_components::compact_action(format!("mobile-rename-{id}"),"Rename",!state.busy)
                                    .on_click(cx.listener(move |view,_,_,cx|{
                                        if view.account_mobile_ui.busy{return;}
                                        view.account_mobile_ui.pending=None;
                                        view.account_mobile_ui.rename_id=Some(edit_id.clone());
                                        view.account_mobile_ui.rename_input.update(cx,|input,cx|input.set_query(&name,cx));
                                        cx.notify();
                                    })))
                                .child(self.mobile_action_button("revoke",&id,"Revoke",cx)));
                            if state.rename_id.as_deref()==Some(id.as_str()){
                                let save_id=id.clone();
                                entry=entry.child(state.rename_input.clone())
                                    .child(native_components::compact_action(format!("mobile-rename-save-{id}"),"Save Name",!state.busy)
                                        .on_click(cx.listener(move |view,_,window,cx|{
                                            if view.account_mobile_ui.rename_id.as_deref()!=Some(save_id.as_str()) || !view.account_mobile_ui.rename_input.update(cx,|input,cx|input.form_action_ready(window,cx)){return;}
                                            let name=view.account_mobile_ui.rename_input.read(cx).query().trim().to_owned();
                                            if name.is_empty() || name.len()>256 || name.chars().any(char::is_control){return;}
                                            view.run_mobile_change("rename".into(),save_id.clone(),Some(name),cx);
                                        })));
                            }
                        }
                        panel=panel.child(entry);
                    }
                    panel=panel.child(self.render_connected_relay_devices(snapshot,cx));
                }
                _=>{}
            }
        } else {
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Local mobile status unavailable."))
                .child(native_components::compact_action(format!("mobile-refresh-{title}"),"Refresh",!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_account_mobile(false,cx))));
        }
        if !account && (state.pending.is_some()||state.rename_id.is_some()){
            panel=panel.child(native_components::compact_action(format!("mobile-cancel-{title}"),"Cancel",!state.busy)
                .on_click(cx.listener(|view,_,_,cx|{view.account_mobile_ui.clear_drafts();cx.notify();})));
        }
        if (title=="Account" || !account) && !state.status.is_empty(){
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child(state.status.clone()));
        }
        panel.into_any_element()
    }
}
