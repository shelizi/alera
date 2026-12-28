//! Local account and mobile companion controls, using the existing Host.
use super::*;
use alera_gpui_desktop::workbench_toast::ToastTone;
use serde_json::Value;
#[path = "native_mobile_pairing_ui.rs"]
mod pairing_ui;
#[path = "native_settings_mobile_devices_ui.rs"]
mod devices_ui;

pub(super) struct AccountMobileUi {
    pairing: pairing_ui::MobilePairingUi,
    account: Option<Value>,
    mobile: Option<Value>,
    busy: bool,
    status: String,
    rename_id: Option<String>,
    rename_input: Entity<QuickOpenInput>,
}

impl AccountMobileUi {
    pub(super) fn new(cx: &mut Context<Workbench>) -> Self {
        let rename_input = cx.new(|cx| QuickOpenInput::with_placeholder("Device name", cx));
        cx.observe(&rename_input, |_,_,cx|cx.notify()).detach();
        Self {account:None,mobile:None,busy:false,status:String::new(),rename_id:None,rename_input,pairing:pairing_ui::MobilePairingUi::new(cx)}
    }

    fn install_mobile(&mut self,value:Value,cx:&mut Context<Workbench>){
        self.pairing.seed(&value,cx);
        self.mobile=Some(value);
    }

    fn clear_drafts(&mut self) {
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
        self.account_mobile_ui.clear_drafts();
        self.account_mobile_ui.pairing.close();
        self.account_mobile_ui.busy=true;
        self.account_mobile_ui.status="Applying...".into();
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
                    Ok(snapshot)=>{state.install_mobile(snapshot,cx);state.status.clear();}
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

    /// The page shows the message only while no snapshot is loaded.
    fn show_mobile_error(&mut self,cx:&mut Context<Self>) {
        let message=tr_message(self.settings_menu_locale, &self.account_mobile_ui.status);
        self.show_toast(ToastTone::Error,message,cx);
    }

    /// Account settings rows in Classic's order. The official sign-in is not
    /// available in this app, so the page explains the private server path.
    fn render_account_setting_row(&self,title:&str,cx:&mut Context<Self>)->gpui::AnyElement {
        use native_settings_row::{divided_rows,setting_button_row,setting_note,setting_switch_row,setting_text};
        let locale=self.settings_menu_locale;
        let state=&self.account_mobile_ui;
        match title {
            "Account"=>{
                let identity=state.account.as_ref().map(|value|&value["identity"]).filter(|value|value.is_object());
                let detail=match identity {
                    Some(identity)=>{
                        let mut parts=vec![identity["email"].as_str().or(identity["displayName"].as_str())
                            .unwrap_or("Alera Account").to_owned()];
                        parts.extend(identity["providers"].as_array().into_iter().flatten()
                            .filter_map(Value::as_str).map(str::to_owned));
                        if let Some(runtime)=state.account.as_ref().and_then(|value|value["runtimeId"].as_str()){
                            parts.push(format!("{} {runtime}",tr(locale,"Runtime")));
                        }
                        parts.join(" · ")
                    }
                    None=>tr(locale,"Your Alera identity protects cloud delivery and stays optional for local features."),
                };
                setting_button_row("account-local-refresh",tr(locale,"Alera Account"),detail,tr(locale,"Refresh"),!state.busy,
                    cx.listener(|view,_,_,cx|view.refresh_account_mobile(true,cx)))
                    .child(setting_note(tr(locale,"Official Alera sign-in is disabled here. Connect a private server under Private Cloud Server.")))
                    .when(!state.status.is_empty(),|row|row.child(setting_note(tr_message(locale, &state.status))))
                    .into_any_element()
            }
            "Mobile Push"=>{
                let push=state.account.as_ref().map(|value|&value["push"]);
                let rows=[
                    ("attention","Attention Required","Notify for waiting or blocked agents, decision gates, and escalations."),
                    ("done","Agent Finished","Notify when an agent finishes a turn."),
                    ("terminalExit","Terminal Ended","Notify when a terminal session exits or is closed."),
                ].into_iter().map(|(key,label,detail)|{
                    let on=push.is_some_and(|push|push[key]==true);
                    setting_switch_row(format!("account-push-{key}"),tr(locale,label),tr(locale,detail),on,false,|_,_,_|{})
                        .into_any_element()
                });
                divided_rows(std::iter::once(div().p_4()
                    .child(setting_note(tr(locale,"Push delivery is unavailable on the private server."))).into_any_element())
                    .chain(rows).collect()).into_any_element()
            }
            _=>div().p_4().flex()
                .child(setting_text(tr(locale,"Ownership"),
                    tr(locale,"Manage and revoke private cloud accounts and devices using the server administrator CLI.")))
                .into_any_element(),
        }
    }

    pub(super) fn render_account_mobile_row(&self,title:&str,cx:&mut Context<Self>)->gpui::AnyElement {
        if self.settings_section.as_deref()==Some("account") {
            self.render_account_setting_row(title,cx)
        } else {
            self.render_mobile_devices_row(title,cx)
        }
    }
}
