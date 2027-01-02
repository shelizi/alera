//! Local private cloud settings shared with Classic through the authenticated
//! no-start Runtime Host CLI. No credentials enter the GPUI state.
use super::*;

#[path = "private_cloud_credentials.rs"]
mod credentials;
use credentials::LocalCredentials;

#[derive(Default)]
pub(super) struct PrivatePreferenceState {
    review: Option<serde_json::Value>,
    choices: serde_json::Map<String, serde_json::Value>,
    history: Vec<u64>,
    pending: bool,
    message: String,
}

enum PreferenceAction {
    Review(Option<u64>),
    History,
    Apply(bool),
    Retry,
}

impl PrivatePreferenceState {
    fn set_review(&mut self, review: serde_json::Value) {
        self.choices.clear();
        if let Some(differences) = review["differences"].as_array() {
            for row in differences {
                if let (Some(path), Some(choice)) =
                    (row["path"].as_str(), row["defaultChoice"].as_str())
                {
                    if matches!(choice, "local" | "remote") {
                        self.choices.insert(path.into(), serde_json::json!(choice));
                    }
                }
            }
        }
        self.pending = review["pending"] == true;
        self.review = Some(review);
    }
    fn choose_all(&mut self, choice: &str) {
        if let Some(rows) = self
            .review
            .as_ref()
            .and_then(|review| review["differences"].as_array())
        {
            self.choices = rows
                .iter()
                .filter_map(|row| {
                    row["path"]
                        .as_str()
                        .map(|path| (path.to_owned(), serde_json::json!(choice)))
                })
                .collect();
        }
    }
    fn ready(&self) -> bool {
        self.review
            .as_ref()
            .and_then(|v| v["differences"].as_array())
            .is_some_and(|rows| {
                rows.iter().all(|row| {
                    row["path"]
                        .as_str()
                        .is_some_and(|path| self.choices.contains_key(path))
                })
            })
    }
}

enum CloudAction {
    Refresh,
    /// The second says to enable the new server at once.
    SetOrigin(String, bool),
    SetEnabled {
        origin: String,
        enabled: bool,
    },
    SignIn(&'static str),
    SignInLocal {
        origin: String,
        credentials: LocalCredentials,
    },
    SignOut,
    CancelSignIn,
}

fn preference_value(value: &serde_json::Value) -> String {
    if value.is_null() {
        return "Not set".into();
    }
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

fn browser_url(provider: &str, value: &str) -> bool {
    let prefix = match provider {
        "google" => "https://accounts.google.com/",
        "github" => "https://github.com/login/oauth/",
        _ => return false,
    };
    value.starts_with(prefix)
        && value.len() <= 8192
        && !value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

impl Workbench {
    pub(super) fn refresh_private_cloud(&mut self, cx: &mut Context<Self>) {
        self.run_private_cloud(CloudAction::Refresh, cx);
    }

    /// Keeps the relay line of the open account page up to date without
    /// touching what else is shown or typed there.
    pub(super) fn watch_private_cloud_relay(&mut self, cx: &mut Context<Self>) {
        self.private_cloud_watch = self.private_cloud_watch.wrapping_add(1);
        let watch = self.private_cloud_watch;
        cx.spawn(async move |view, cx| {
            let mut wait = 5;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(wait))
                    .await;
                let Ok(Some((bridge, request))) = view.update(cx, |view, _| {
                    let open = view.settings_section.as_deref() == Some("account")
                        && view.private_cloud_watch == watch;
                    open.then(|| {
                        let bridge = view
                            .runtime_bridge
                            .clone()
                            .filter(|_| crate::native_account_devices_ui::window_shown());
                        (bridge, view.private_cloud_request)
                    })
                }) else {
                    break;
                };
                // Nobody sees a hidden window.
                let Some(bridge) = bridge else {
                    continue;
                };
                let status = cx
                    .background_spawn(async move { bridge.private_cloud_status() })
                    .await;
                let Ok(status) = status else {
                    wait = (wait * 2).min(60);
                    continue;
                };
                wait = 5;
                let _ = view.update(cx, |view, cx| {
                    if view.private_cloud_request != request || view.private_cloud_busy {
                        return;
                    }
                    if let Some(snapshot) = view.private_cloud_snapshot.as_mut() {
                        snapshot["relayStatus"] = status["relayStatus"].clone();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn prompt_private_cloud_local(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.private_cloud_busy {
            return;
        }
        let Some(snapshot) = self.private_cloud_snapshot.as_ref() else {
            return;
        };
        if snapshot["cloudEnabled"] != true
            || snapshot["canEnable"] != true
            || snapshot["accountOperationPending"] != false
            || snapshot["account"].is_object()
        {
            return;
        }
        let Some(origin) = snapshot["activeOrigin"].as_str().map(str::to_owned) else {
            return;
        };
        let Ok(owner) = credentials::owner_of(window) else {
            self.private_cloud_sign_in_unavailable(cx);
            return;
        };
        let locale = self.settings_menu_locale;
        self.private_cloud_busy = true;
        // A task of its own, outside this click handler: see the credentials
        // module for why the prompt must not open inside it.
        cx.spawn(async move |view, cx| {
            let result = credentials::prompt(locale, owner, &origin);
            let _ = view.update(cx, |view, cx| {
                view.private_cloud_busy = false;
                match result {
                    Ok(Some(credentials)) => view.run_private_cloud(
                        CloudAction::SignInLocal {
                            origin,
                            credentials,
                        },
                        cx,
                    ),
                    Ok(None) => cx.notify(),
                    Err(_) => view.private_cloud_sign_in_unavailable(cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn private_cloud_sign_in_unavailable(&mut self, cx: &mut Context<Self>) {
        self.private_cloud_status =
            "Secure local sign-in dialog unavailable. Sign in using Classic.".into();
        cx.notify();
    }

    fn run_private_cloud(&mut self, action: CloudAction, cx: &mut Context<Self>) {
        if self.private_cloud_busy {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.private_cloud_snapshot = None;
            self.private_cloud_status = "Existing Runtime Host is unavailable.".into();
            cx.notify();
            return;
        };
        self.private_cloud_preferences = PrivatePreferenceState::default();
        self.forget_lead_settings();
        let replace_draft = matches!(&action, CloudAction::SetOrigin(..))
            || self.private_cloud_input.read(cx).query().is_empty()
            || self
                .private_cloud_snapshot
                .as_ref()
                .and_then(|v| v["nextStartOrigin"].as_str())
                == Some(self.private_cloud_input.read(cx).query());
        self.private_cloud_busy = true;
        self.private_cloud_request = self.private_cloud_request.wrapping_add(1);
        let request = self.private_cloud_request;
        self.private_cloud_status = "Contacting local Runtime Host…".into();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let result: std::io::Result<(Option<serde_json::Value>,Option<String>)> = (|| {
                    let status = match action {
                        CloudAction::Refresh => bridge.private_cloud_status()?,
                        CloudAction::SetOrigin(origin, connect) => {
                            let status = bridge.private_cloud_set_origin(&origin)?;
                            // Only when the user asked for it: consent is never
                            // carried over to another server.
                            let active = status["activeOrigin"].as_str().map(str::to_owned);
                            match active {
                                Some(active) if connect && status["restartRequired"] != true => {
                                    bridge.private_cloud_set_enabled(&active, true)?
                                }
                                _ => status,
                            }
                        }
                        CloudAction::SetEnabled{origin,enabled} => bridge.private_cloud_set_enabled(&origin,enabled)?,
                        CloudAction::SignIn(provider) => {
                            let reply = bridge.private_cloud_sign_in(provider)?;
                            let url = reply["authorizationUrl"].as_str().filter(|url| browser_url(provider,url))
                                .ok_or_else(|| std::io::Error::other("Unexpected provider authorization URL"))?.to_owned();
                            return Ok((bridge.private_cloud_status().ok(),Some(url)));
                        }
                        CloudAction::SignInLocal { origin, credentials } => {
                            bridge.private_cloud_sign_in_local(&origin, &credentials.login, &credentials.password)?;
                            bridge.private_cloud_status()?
                        }
                        CloudAction::SignOut => { bridge.private_cloud_sign_out()?; bridge.private_cloud_status()? }
                        CloudAction::CancelSignIn => { bridge.private_cloud_cancel_sign_in()?; bridge.private_cloud_status()? }
                    };
                    Ok((Some(status),None))
                })();
                result
            }).await;
            view.update(cx, |view,cx| {
                if view.private_cloud_request != request { return; }
                view.private_cloud_busy = false;
                match result {
                    Ok((snapshot,url)) => {
                        if replace_draft {
                            if let Some(origin) = snapshot.as_ref().and_then(|v|v["nextStartOrigin"].as_str()) {
                                view.private_cloud_input.update(cx,|input,cx| {input.set_query(origin,cx);});
                            }
                        }
                        view.private_cloud_snapshot = snapshot;
                        if let Some(url) = url {
                            cx.open_url(&url);
                            view.private_cloud_status = "Complete sign-in in your browser, then Refresh.".into();
                        } else {
                            view.private_cloud_status = "Shared Runtime Host settings updated.".into();
                        }
                    }
                    Err(_) => {
                        view.private_cloud_snapshot = None;
                        view.private_cloud_status = "Private cloud request failed. Refresh and retry; check the running Host version.".into();
                    }
                }
                view.refresh_account_devices(cx);
                view.refresh_account_admin(cx);
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn run_private_preferences(&mut self, action: PreferenceAction, cx: &mut Context<Self>) {
        use serde_json::json;
        if self.private_cloud_busy {
            return;
        }
        let Some(snapshot) = self.private_cloud_snapshot.as_ref() else {
            return;
        };
        if snapshot["cloudEnabled"] != true
            || snapshot["canEnable"] != true
            || snapshot["accountOperationPending"] != false
        {
            return;
        }
        let (Some(origin), Some(account)) = (
            snapshot["activeOrigin"].as_str(),
            snapshot["account"]["accountId"].as_str(),
        ) else {
            return;
        };
        let origin = origin.to_owned();
        let account = account.to_owned();
        let state = &self.private_cloud_preferences;
        let (verb, operation) = match action {
            PreferenceAction::Review(revision) => ("review", json!({"revision":revision})),
            PreferenceAction::History => ("history", json!({})),
            PreferenceAction::Retry if state.pending => ("retry", json!({})),
            PreferenceAction::Apply(upload) if state.ready() => {
                let review = state.review.as_ref().unwrap();
                (
                    "apply",
                    json!({
                        "fingerprint":review["fingerprint"],
                    "reviewStamp":review["reviewStamp"],
                        "headRevision":review["headRevision"],
                        "sourceRevision":review["sourceRevision"],
                        "choices":state.choices,
                        "upload":upload,
                    }),
                )
            }
            _ => return,
        };
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        self.private_cloud_busy = true;
        self.private_cloud_request = self.private_cloud_request.wrapping_add(1);
        let request = self.private_cloud_request;
        self.private_cloud_preferences.message = "Contacting your private server…".into();
        cx.spawn(async move |view,cx|{
            let result=cx.background_spawn(async move{
                bridge.private_cloud_preferences(verb,&origin,&account,&operation)
            }).await;
            view.update(cx,|view,cx|{
                if view.private_cloud_request!=request {return;}
                view.private_cloud_busy=false;
                let state=&mut view.private_cloud_preferences;
                match result{
                    Ok(value) if verb=="review" && value["fingerprint"].as_str().is_some() && value["reviewStamp"].as_str().is_some() && value["differences"].is_array()=>{
                        state.set_review(value);
                        state.message="Review the differences, then choose how to apply.".into();
                    }
                    Ok(value) if verb=="history" && value["revisions"].is_array()=>{
                        state.history=value["revisions"].as_array().unwrap().iter().filter_map(serde_json::Value::as_u64).take(100).collect();
                        state.message=if state.history.is_empty(){"No shared revisions yet.".into()}else{"Choose a revision to review before restoring.".into()};
                    }
                    Ok(value) if verb=="apply" || verb=="retry"=>{
                        state.pending=value["pending"]==true;
                        state.review=None;
                        state.choices.clear();
                        state.history.clear();
                        state.message=if state.pending{
                            "Applied locally. Upload not confirmed; retry the pending upload.".into()
                        }else if verb=="retry"{
                            "Pending upload completed.".into()
                        }else{
                            "Preferences applied.".into()
                        };
                        view.refresh_shared_desktop_settings(cx);
                    }
                    _=>{
                        // Do not retry a stale proposal or silently issue a new upload.
                        state.review=None;
                        state.choices.clear();
                        state.message="Private preference operation failed. Review again; a pending upload may remain.".into();
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    /// Configuration Sync page content: the manual review when this device is
    /// signed in to a private server, otherwise how to get there.
    pub(super) fn render_private_preferences_page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let snapshot = self.private_cloud_snapshot.as_ref();
        if snapshot.is_some_and(|v| {
            v["cloudEnabled"] == true
                && v["canEnable"] == true
                && v["accountOperationPending"] == false
                && v["account"].is_object()
        }) {
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.render_private_preferences(cx))
                .child(self.render_lead_settings(cx))
                .into_any_element();
        }
        let message = if self.private_cloud_busy {
            "Loading..."
        } else if snapshot.is_none() {
            "Settings unavailable"
        } else {
            "Connect a private server and sign in under Account to sync configuration."
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(native_settings_row::setting_note(tr(locale, message)).flex_1())
            .child(
                native_components::compact_action(
                    "configuration-sync-refresh",
                    tr(locale, "Refresh"),
                    !self.private_cloud_busy,
                )
                .on_click(cx.listener(|view, _, _, cx| view.refresh_private_cloud(cx))),
            )
            .child(
                native_components::action_button(
                    "configuration-sync-account",
                    tr(locale, "Open Account"),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let _ = view.show_native_settings_section("account", cx);
                })),
            )
            .into_any_element()
    }

    fn render_private_preferences(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.private_cloud_preferences;
        let idle = !self.private_cloud_busy;
        let mut panel=div().flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(locale, "Private Preference Sync")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Review and apply manually. Commands, prompts, credentials and remote service URLs remain local. The server operator can read shared preferences.")))
            .child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action("private-prefs-review",tr(locale, "Review Changes"),idle)
                    .on_click(cx.listener(|view,_,_,cx|view.run_private_preferences(PreferenceAction::Review(None),cx))))
                .child(native_components::compact_action("private-prefs-history",tr(locale, "History"),idle)
                    .on_click(cx.listener(|view,_,_,cx|view.run_private_preferences(PreferenceAction::History,cx))))
                .when(state.pending,|row|row.child(native_components::compact_action("private-prefs-retry",tr(locale, "Retry Pending Upload"),idle)
                    .on_click(cx.listener(|view,_,_,cx|view.run_private_preferences(PreferenceAction::Retry,cx))))));
        if !state.history.is_empty() {
            let mut history = div().flex().flex_wrap().gap_1();
            for revision in state.history.iter().copied() {
                history = history.child(
                    native_components::compact_action(
                        format!("private-prefs-revision-{revision}"),
                        format!("v{revision}"),
                        idle,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.run_private_preferences(PreferenceAction::Review(Some(revision)), cx)
                    })),
                );
            }
            panel = panel.child(history);
        }
        if let Some(review) = state.review.as_ref() {
            let rows = review["differences"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let head = review["headRevision"]
                .as_u64()
                .map(|n| n.to_string())
                .unwrap_or_else(|| "None".into());
            let source = review["sourceRevision"]
                .as_u64()
                .map(|n| n.to_string())
                .unwrap_or_else(|| "Empty".into());
            panel = panel
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                    "{} v{head} · {} v{source} · {} {}",
                    tr(locale, "Shared"), tr(locale, "Reviewing"), rows.len(), tr(locale, "differences")
                )))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            native_components::compact_action(
                                "private-prefs-keep-local",
                                tr(locale, "Keep All Local"),
                                idle,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.private_cloud_preferences.choose_all("local");
                                cx.notify();
                            })),
                        )
                        .child(
                            native_components::compact_action(
                                "private-prefs-keep-remote",
                                tr(locale, "Keep All Server"),
                                idle,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.private_cloud_preferences.choose_all("remote");
                                cx.notify();
                            })),
                        ),
                );
            for (index, row) in rows.iter().enumerate() {
                let Some(path) = row["path"].as_str() else {
                    continue;
                };
                let label = path
                    .trim_start_matches("/desktop/settings/")
                    .replace('/', " / ");
                let local = preference_value(&row["local"]);
                let remote = preference_value(&row["remote"]);
                let choice = state.choices.get(path).and_then(serde_json::Value::as_str);
                let local_path = path.to_owned();
                let remote_path = path.to_owned();
                panel = panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .py_1()
                        .child(div().text_xs().child(label))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(format!("{}: {local}  |  {}: {remote}", tr(locale, "Local"), tr(locale, "Server"))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .child(
                                    native_components::compact_action(
                                        format!("private-prefs-local-{index}"),
                                        if choice == Some("local") {
                                            format!("{} ✓", tr(locale, "Keep Local"))
                                        } else {
                                            tr(locale, "Keep Local")
                                        },
                                        idle,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.private_cloud_preferences.choices.insert(
                                                local_path.clone(),
                                                serde_json::json!("local"),
                                            );
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    native_components::compact_action(
                                        format!("private-prefs-remote-{index}"),
                                        if choice == Some("remote") {
                                            format!("{} ✓", tr(locale, "Keep Server"))
                                        } else {
                                            tr(locale, "Keep Server")
                                        },
                                        idle,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.private_cloud_preferences.choices.insert(
                                                remote_path.clone(),
                                                serde_json::json!("remote"),
                                            );
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                );
            }
            let ready = idle && state.ready();
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        native_components::compact_action(
                            "private-prefs-apply",
                            tr(locale, "Apply Locally"),
                            ready,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.run_private_preferences(PreferenceAction::Apply(false), cx)
                        })),
                    )
                    .child(
                        native_components::compact_action(
                            "private-prefs-publish",
                            tr(locale, "Apply and Upload"),
                            ready,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.run_private_preferences(PreferenceAction::Apply(true), cx)
                        })),
                    ),
            );
        }
        panel
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &state.message)),
            )
            .into_any_element()
    }

    pub(super) fn render_private_cloud_settings(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let snapshot = self.private_cloud_snapshot.as_ref();
        let enabled = snapshot.is_some_and(|v| v["cloudEnabled"] == true);
        let can_enable = snapshot
            .is_some_and(|v| v["canEnable"] == true && v["accountOperationPending"] == false);
        let pending = snapshot.is_some_and(|v| v["accountOperationPending"] == true);
        let sign_in_pending = snapshot.is_some_and(|v| v["signInPending"] == true);
        let signed_in = snapshot.is_some_and(|v| v["account"].is_object());
        let active = snapshot
            .and_then(|v| v["activeOrigin"].as_str())
            .unwrap_or("Unavailable")
            .to_owned();
        let next = snapshot
            .and_then(|v| v["nextStartOrigin"].as_str())
            .unwrap_or("Unavailable");
        let relay = snapshot
            .and_then(|v| v["relayStatus"]["state"].as_str())
            .unwrap_or("unknown");
        let email = snapshot
            .and_then(|v| v["account"]["email"].as_str())
            .unwrap_or("Signed out");
        let idle = !self.private_cloud_busy;
        let mut panel = div().p_4().flex().flex_col().gap_3()
            .child(native_settings_row::setting_text(tr(locale, "Private Cloud Server"),
                tr(locale, "Connect only to your own trusted server. Approved mobile devices have full remote control.")))
            .child(div().text_sm().child(format!("{}: {active}", tr(locale, "Active"))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{}: {next}", tr(locale, "Next Start"))))
            .child(self.private_cloud_input.clone())
            .child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action("private-cloud-save",tr(locale, "Save Server URL"),idle && snapshot.is_some() && !pending)
                    .on_click(cx.listener(|view,_,_,cx|{
                        let origin=view.private_cloud_input.read(cx).query().trim().to_owned();
                        if !origin.is_empty() && origin.len() <= 2048 {
                            view.run_private_cloud(CloudAction::SetOrigin(origin, false),cx);
                        }
                    })))
                .when(enabled, |row| row.child(native_components::compact_action("private-cloud-save-connect",tr(locale, "Save And Connect"),idle && !pending)
                    .on_click(cx.listener(|view,_,_,cx|{
                        let origin=view.private_cloud_input.read(cx).query().trim().to_owned();
                        if !origin.is_empty() && origin.len() <= 2048 {
                            view.run_private_cloud(CloudAction::SetOrigin(origin, true),cx);
                        }
                    }))))
                .child(native_components::compact_action("private-cloud-refresh",tr(locale,"Refresh"),idle)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_private_cloud(cx)))))
            .child(div().text_sm().child(format!("{}: {relay}", tr(locale, "Relay"))))
            .children(snapshot
                .and_then(|v| v["relayStatus"]["lastError"].as_str())
                .filter(|_| relay != "connected")
                .map(|error| div().text_xs().text_color(rgb(MUTED)).child(error.to_owned())))
            .child(div().text_sm().child(format!("{}: {email}", tr(locale, "Account"))));
        if snapshot.is_some_and(|v| v["environmentOverride"] == true) {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "ALERA_CLOUD_URL overrides the saved server.")),
            );
        }
        if snapshot.is_some_and(|v| v["restartRequired"] == true) {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "Restart Runtime Host to apply the saved URL before enabling.")),
            );
        }
        if enabled {
            let disable_origin = active.clone();
            let retry_origin = active.clone();
            panel = panel.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        native_components::compact_action(
                            "private-cloud-disable",
                            tr(locale, "Disable Relay"),
                            idle,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.run_private_cloud(
                                CloudAction::SetEnabled {
                                    origin: disable_origin.clone(),
                                    enabled: false,
                                },
                                cx,
                            )
                        })),
                    )
                    .child(
                        native_components::compact_action(
                            "private-cloud-reconnect",
                            tr(locale, "Reconnect"),
                            idle && can_enable,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.run_private_cloud(
                                CloudAction::SetEnabled {
                                    origin: retry_origin.clone(),
                                    enabled: true,
                                },
                                cx,
                            )
                        })),
                    ),
            );
            if sign_in_pending {
                panel = panel.child(
                    native_components::compact_action(
                        "private-cloud-cancel-sign-in",
                        tr(locale, "Cancel Browser Sign-In"),
                        idle,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.run_private_cloud(CloudAction::CancelSignIn, cx)
                    })),
                );
            } else if signed_in {
                panel = panel.child(
                    native_components::compact_action(
                        "private-cloud-sign-out",
                        tr(locale, "Sign Out"),
                        idle && !pending,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.run_private_cloud(CloudAction::SignOut, cx)
                    })),
                );
            } else {
                panel = panel.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            native_components::compact_action(
                                "private-cloud-local",
                                tr(locale, "Sign In with Local Account"),
                                idle && !pending && can_enable && cfg!(windows),
                            )
                            .on_click(cx.listener(
                                |view, _, window, cx| view.prompt_private_cloud_local(window, cx),
                            )),
                        )
                        .child(
                            native_components::compact_action(
                                "private-cloud-google",
                                tr(locale, "Sign In with Google"),
                                idle && !pending,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.run_private_cloud(CloudAction::SignIn("google"), cx)
                            })),
                        )
                        .child(
                            native_components::compact_action(
                                "private-cloud-github",
                                tr(locale, "Sign In with GitHub"),
                                idle && !pending,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.run_private_cloud(CloudAction::SignIn("github"), cx)
                            })),
                        ),
                );
            }
        } else {
            panel = panel.child(
                native_components::compact_action(
                    "private-cloud-enable",
                    tr(locale, "Enable Trusted Private Relay (Full Control)"),
                    idle && can_enable,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.run_private_cloud(
                        CloudAction::SetEnabled {
                            origin: active.clone(),
                            enabled: true,
                        },
                        cx,
                    )
                })),
            );
        }
        if enabled && !signed_in && !cfg!(windows) {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, "Local password sign-in requires Classic on this platform.")),
            );
        }
        panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Approve runtime and mobile keys with the private server administrator. Push delivery and public MCP are disabled.")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &self.private_cloud_status)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{browser_url, PrivatePreferenceState};
    #[test]
    fn private_preference_review_requires_every_difference_and_resets_choices() {
        let mut state = PrivatePreferenceState::default();
        assert!(!state.ready());
        state.set_review(serde_json::json!({"pending":true,"differences":[{"path":"/desktop/settings/terminal/fontSize","defaultChoice":null},{"path":"/desktop/settings/terminal/cursorBlink","defaultChoice":"local"}]}));
        assert!(!state.ready());
        assert!(state.pending);
        state.choose_all("remote");
        assert!(state.ready());
        assert!(state.choices.values().all(|v| v == "remote"));
        state.set_review(serde_json::json!({"pending":false,"differences":[{"path":"/desktop/settings/editor/tabSize","defaultChoice":null}]}));
        assert!(!state.pending);
        assert!(!state.ready());
        assert!(state.choices.is_empty());
    }
    #[test]
    fn private_cloud_browser_url_is_bound_to_oauth_provider() {
        assert!(browser_url(
            "google",
            "https://accounts.google.com/o/oauth2/v2/auth?state=fixture"
        ));
        assert!(browser_url(
            "github",
            "https://github.com/login/oauth/authorize?state=fixture"
        ));
        for url in [
            "https://accounts.google.com.example.test/",
            "https://accounts.google.com@other.test/",
            "file:///fixture",
            "http://accounts.google.com/",
            "https://accounts.google.com/\\evil",
        ] {
            assert!(!browser_url("google", url), "{url}");
        }
    }
}
