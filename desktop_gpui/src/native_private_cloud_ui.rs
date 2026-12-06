//! Local private cloud settings shared with Classic through the authenticated
//! no-start Runtime Host CLI. No credentials enter the GPUI state.
use super::*;

enum CloudAction {
    Refresh,
    SetOrigin(String),
    SetEnabled { origin: String, enabled: bool },
    SignIn(&'static str),
    SignOut,
    CancelSignIn,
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
        let replace_draft = matches!(&action, CloudAction::SetOrigin(_))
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
                        CloudAction::SetOrigin(origin) => bridge.private_cloud_set_origin(&origin)?,
                        CloudAction::SetEnabled{origin,enabled} => bridge.private_cloud_set_enabled(&origin,enabled)?,
                        CloudAction::SignIn(provider) => {
                            let reply = bridge.private_cloud_sign_in(provider)?;
                            let url = reply["authorizationUrl"].as_str().filter(|url| browser_url(provider,url))
                                .ok_or_else(|| std::io::Error::other("Unexpected provider authorization URL"))?.to_owned();
                            return Ok((bridge.private_cloud_status().ok(),Some(url)));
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
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    pub(super) fn render_private_cloud_settings(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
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
        let mut panel = div().px_4().pb_4().flex().flex_col().gap_3()
            .child(div().text_xs().text_color(rgb(MUTED)).child("Connect only to your own trusted server. Approved mobile devices have full remote control."))
            .child(div().text_sm().child(format!("Active: {active}")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("Next start: {next}")))
            .child(self.private_cloud_input.clone())
            .child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action("private-cloud-save","Save server URL",idle && snapshot.is_some() && !pending)
                    .on_click(cx.listener(|view,_,_,cx|{
                        let origin=view.private_cloud_input.read(cx).query().trim().to_owned();
                        if !origin.is_empty() && origin.len() <= 2048 {
                            view.run_private_cloud(CloudAction::SetOrigin(origin),cx);
                        }
                    })))
                .child(native_components::compact_action("private-cloud-refresh","Refresh",idle)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_private_cloud(cx)))))
            .child(div().text_sm().child(format!("Relay: {relay}")))
            .child(div().text_sm().child(format!("Account: {email}")));
        if snapshot.is_some_and(|v| v["environmentOverride"] == true) {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("ALERA_CLOUD_URL overrides the saved server."),
            );
        }
        if snapshot.is_some_and(|v| v["restartRequired"] == true) {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Restart Runtime Host to apply the saved URL before enabling."),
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
                            "Disable relay",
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
                            "Reconnect",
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
                        "Cancel browser sign-in",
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
                        "Sign out",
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
                                "private-cloud-google",
                                "Sign in with Google",
                                idle && !pending,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.run_private_cloud(CloudAction::SignIn("google"), cx)
                            })),
                        )
                        .child(
                            native_components::compact_action(
                                "private-cloud-github",
                                "Sign in with GitHub",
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
                    "Enable trusted private relay (full control)",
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
        panel.child(div().text_xs().text_color(rgb(MUTED)).child("Approve runtime and mobile keys with the private server administrator. Push delivery and public MCP are disabled."))
            .child(div().text_xs().text_color(rgb(MUTED)).child(self.private_cloud_status.clone()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::browser_url;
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
