//! Mobile Devices page: gateway, pairing, active offers and linked devices.
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, empty_state, field};
use crate::native_settings_row::{
    divided_rows, setting_button_row, setting_dropdown, setting_note, setting_row,
    setting_switch_row, setting_text, CONTROL_WIDTH,
};
use alera_gpui_desktop::mobile_pairing::PairingGrant;
use alera_gpui_desktop::settings_menu_catalog::{first_matching_group_index_localized, section};
use gpui::SharedString;

fn seconds_until(raw: &str) -> Option<i64> {
    let expiry = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
    Some((expiry.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds())
}

/// Classic's short expiry text: whole minutes, then seconds.
fn expiry_label(locale: UiLocale, seconds: i64) -> String {
    if seconds < 0 {
        return tr(locale, "Expired");
    }
    let time = if seconds >= 60 {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    };
    tr(locale, "Expires in {time}").replace("{time}", &time)
}

fn local_timestamp(raw: &str) -> Option<String> {
    let time = chrono::DateTime::parse_from_rfc3339(raw).ok()?;
    Some(
        time.with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
    )
}

fn device_detail(locale: UiLocale, device: &Value) -> String {
    let unknown = tr(locale, "Unknown");
    let ip = device["lastIp"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(&unknown);
    let added = device["pairedAt"]
        .as_str()
        .and_then(local_timestamp)
        .unwrap_or_else(|| unknown.clone());
    let last_connected = device["lastSeenAt"]
        .as_str()
        .and_then(local_timestamp)
        .unwrap_or_else(|| unknown.clone());
    let mut parts = Vec::with_capacity(4);
    if let Some(revoked) = device["revokedAt"].as_str().and_then(local_timestamp) {
        parts.push(format!("{} {revoked}", tr(locale, "Revoked")));
    }
    parts.push(format!("{}: {ip}", tr(locale, "IP")));
    parts.push(format!("{}: {added}", tr(locale, "Added")));
    parts.push(format!(
        "{}: {last_connected}",
        tr(locale, "Last connected")
    ));
    parts.join(" · ")
}

fn mode_detail(mode: &str) -> &'static str {
    match mode {
        "loopback" => "Only this machine can reach the gateway.",
        "tailscale" => "Devices on your Tailnet reach the gateway over Tailscale.",
        "netbird" => "Devices on your NetBird network reach the gateway over NetBird.",
        "lan" => "Direct encrypted connection over your local Wi-Fi, Ethernet or private VPN.",
        _ => "Configure the bind host and endpoint yourself.",
    }
}

fn is_overlay(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ip) => {
            let bytes = ip.octets();
            bytes[0] == 100 && (64..=127).contains(&bytes[1])
        }
        std::net::IpAddr::V6(ip) => ip.octets()[..6] == [0xfd, 0x7a, 0x11, 0x5c, 0xa1, 0xe0],
    }
}

/// Hint for a manual bind host, or nothing for this machine only.
fn bind_host_hint(host: &str) -> Option<&'static str> {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) if ip.is_unspecified() => {
            Some("Choose a specific address. An address for all interfaces cannot be saved here.")
        }
        Ok(ip) if ip.is_loopback() => None,
        Ok(ip) if is_overlay(ip) => Some(
            "Devices connect over a private overlay network - both devices must be connected to the same overlay",
        ),
        _ => Some(
            "Devices outside this machine must connect through wss:// - use a TLS proxy or a VPN address and provide a custom endpoint",
        ),
    }
}

/// The address used when the user picks LAN: the saved one if it is still
/// assigned to this computer, otherwise the first one the Host reports.
fn lan_host(saved: &str, addresses: &[String]) -> Option<String> {
    addresses
        .iter()
        .find(|address| *address == saved)
        .or_else(|| addresses.first())
        .cloned()
}

impl Workbench {
    fn lan_addresses(&self) -> Vec<String> {
        self.account_mobile_ui
            .mobile
            .as_ref()
            .and_then(|snapshot| snapshot["lanAddresses"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }

    /// Like Classic, picking a mode applies it at once with the saved port.
    fn select_mobile_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        let Some(snapshot) = self.account_mobile_ui.mobile.as_ref() else {
            return;
        };
        let gateway = &snapshot["gateway"];
        let saved = gateway["bindHost"].as_str().unwrap_or_default().to_owned();
        let netbird = gateway["netbirdEndpoint"]
            .as_str()
            .unwrap_or("ip")
            .to_owned();
        let port = gateway["port"]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok());
        let host = match mode {
            "lan" => lan_host(&saved, &self.lan_addresses()),
            "manual" => Some(saved),
            _ => Some(String::new()),
        };
        let (Some(host), Some(port)) = (host, port) else {
            return;
        };
        self.apply_mobile_gateway(mode.to_owned(), host, port, netbird, cx);
    }

    fn select_netbird_endpoint(&mut self, endpoint: &str, cx: &mut Context<Self>) {
        let port = self
            .account_mobile_ui
            .mobile
            .as_ref()
            .and_then(|snapshot| snapshot["gateway"]["port"].as_u64())
            .and_then(|port| u16::try_from(port).ok());
        if let Some(port) = port {
            self.apply_mobile_gateway("netbird".into(), String::new(), port, endpoint.into(), cx);
        }
    }

    fn confirm_mobile_change(
        &mut self,
        action: &'static str,
        id: String,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let (title, message, confirm) = match action {
            "revoke" => (
                "Revoke {name}",
                "The device loses access and active sessions disconnect immediately. This cannot be undone.",
                "Revoke",
            ),
            "delete" => (
                "Delete {name}",
                "Permanently removes this revoked device record from the list. This cannot be undone.",
                "Delete",
            ),
            _ => (
                "Cancel Pairing Offer",
                "The offer becomes unusable immediately.",
                "Cancel Offer",
            ),
        };
        confirm_settings_action(
            tr(locale, title).replace("{name}", name),
            tr(locale, message),
            tr(locale, confirm),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| view.run_mobile_change(action.into(), id.clone(), None, cx),
            window,
            cx,
        );
    }

    pub(super) fn render_mobile_devices_row(
        &self,
        title: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.account_mobile_ui;
        let Some(snapshot) = state.mobile.as_ref() else {
            let detail = if state.status.is_empty() {
                String::new()
            } else {
                tr_message(locale, &state.status)
            };
            return setting_button_row(
                format!("mobile-refresh-{title}"),
                tr(locale, "Mobile access unavailable"),
                detail,
                tr(locale, "Refresh"),
                !state.busy,
                cx.listener(|view, _, _, cx| view.refresh_account_mobile(false, cx)),
            )
            .into_any_element();
        };
        match title {
            "Mobile Gateway" => self.render_mobile_gateway(snapshot, cx),
            "Link A Device" => self.render_mobile_link(snapshot, cx),
            "Active Pairing Offers" => self.render_mobile_offers(snapshot, cx),
            _ => self.render_mobile_devices(snapshot, cx),
        }
    }

    fn render_mobile_gateway(&self, snapshot: &Value, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.account_mobile_ui;
        let pairing = &state.pairing;
        let ready = !state.busy;
        let gateway = &snapshot["gateway"];
        let mode = pairing.mode.as_str();
        let remote = gateway["remoteAccessEnabled"] == true;
        let info = |title: &str, detail: &str| {
            div()
                .p_4()
                .flex()
                .child(setting_text(tr(locale, title), tr(locale, detail)))
                .into_any_element()
        };
        let mut rows = vec![
            setting_switch_row(
                "mobile-gateway-enabled",
                tr(locale, "Enable Mobile Access"),
                tr(locale, "Accept connections from paired mobile devices."),
                gateway["enabled"] == true,
                ready,
                cx.listener(|view, on: &bool, _, cx| {
                    let next = if *on { "enable" } else { "disable" };
                    view.run_mobile_change("gateway".into(), next.into(), None, cx);
                }),
            )
            .into_any_element(),
            setting_switch_row(
                "mobile-remote-access",
                tr(locale, "Enable Remote Access"),
                tr(locale, "Allow signed-in Alera mobile devices to discover this runtime and use the encrypted relay."),
                remote,
                false,
                |_, _, _| {},
            )
            .child(setting_note(tr(locale, "Remote access can only be changed in Alera Classic.")))
            .into_any_element(),
        ];
        if remote {
            rows.push(info(
                "Relay Status",
                "This runtime does not report relay connection health.",
            ));
        }
        let addresses = self.lan_addresses();
        let modes = [
            ("loopback", tr(locale, "This Device")),
            ("tailscale", "Tailscale".to_owned()),
            ("netbird", "NetBird".to_owned()),
            ("lan", "LAN".to_owned()),
            ("manual", tr(locale, "Manual")),
        ]
        .into_iter()
        .filter(|(value, _)| *value != "lan" || mode == "lan" || !addresses.is_empty())
        .map(|(value, label)| (value.to_owned(), SharedString::from(label)));
        rows.push(
            setting_row(
                tr(locale, "Connection Mode"),
                tr(locale, mode_detail(mode)),
                CONTROL_WIDTH,
                setting_dropdown(
                    "mobile-gateway-mode",
                    mode,
                    modes,
                    ready,
                    cx.listener(|view, mode: &str, _, cx| view.select_mobile_mode(mode, cx)),
                ),
            )
            .into_any_element(),
        );
        match mode {
            "tailscale" => rows.push(info(
                "Tailscale Status",
                "Unknown. This app does not receive the Tailscale status.",
            )),
            "netbird" => {
                rows.push(info(
                    "NetBird Status",
                    "Unknown. This app does not receive the NetBird status.",
                ));
                let endpoints = [
                    ("ip", "IP Address"),
                    ("dns", "DNS Hostname"),
                    ("interface", "Private Interface"),
                ]
                .map(|(value, label)| (value.to_owned(), SharedString::from(tr(locale, label))));
                rows.push(
                    setting_row(
                        tr(locale, "NetBird Endpoint"),
                        tr(locale, "Address included in new pairing offers."),
                        CONTROL_WIDTH,
                        setting_dropdown(
                            "mobile-netbird-endpoint",
                            &pairing.netbird,
                            endpoints,
                            ready,
                            cx.listener(|view, endpoint: &str, _, cx| {
                                view.select_netbird_endpoint(endpoint, cx)
                            }),
                        ),
                    )
                    .into_any_element(),
                );
            }
            "lan" => {
                let host = pairing.host.read(cx).query().to_owned();
                rows.push(
                    setting_row(
                        tr(locale, "LAN Address"),
                        tr(
                            locale,
                            "Select the local IPv4 address that your phone can reach.",
                        ),
                        CONTROL_WIDTH,
                        setting_dropdown(
                            "mobile-lan-address",
                            &host,
                            addresses
                                .into_iter()
                                .map(|address| (address.clone(), SharedString::from(address))),
                            ready,
                            cx.listener(|view, address: &str, _, cx| {
                                view.account_mobile_ui
                                    .pairing
                                    .host
                                    .update(cx, |input, cx| input.set_query(address, cx));
                                cx.notify();
                            }),
                        ),
                    )
                    .into_any_element(),
                );
                rows.push(info(
                    "TLS Security",
                    "The host generates a private TLS identity. The pairing QR includes its certificate fingerprint.",
                ));
            }
            "manual" => {
                rows.push(
                    setting_row(
                        tr(locale, "Bind Host"),
                        tr(locale, "Interface the gateway listens on."),
                        CONTROL_WIDTH,
                        field(&pairing.host),
                    )
                    .into_any_element(),
                );
                if let Some(hint) = bind_host_hint(pairing.host.read(cx).query()) {
                    rows.push(info("Network Hint", hint));
                }
            }
            _ => {}
        }
        if cfg!(windows) {
            match mode {
                "tailscale" | "netbird" => rows.push(info(
                    "Windows Firewall",
                    "If the phone cannot connect, allow Alera through Windows Firewall for incoming connections on the gateway port.",
                )),
                "lan" => rows.push(info(
                    "Windows Firewall",
                    "If needed, allow Alera on the selected gateway port for the trusted private subnet only.",
                )),
                _ => {}
            }
        }
        rows.push(
            setting_row(
                tr(locale, "Port"),
                tr(locale, "Gateway listener port."),
                CONTROL_WIDTH,
                field(&pairing.port),
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                tr(locale, "Apply Gateway Settings"),
                tr(locale, "Persist gateway changes."),
                CONTROL_WIDTH,
                div()
                    .flex()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "mobile-local-refresh",
                            tr(locale, "Refresh"),
                            false,
                            false,
                        )
                        .disabled(!ready)
                        .on_click(
                            cx.listener(|view, _, _, cx| view.refresh_account_mobile(false, cx)),
                        ),
                    )
                    .child(
                        native_components::action_button(
                            "apply-mobile-gateway",
                            tr(locale, if ready { "Apply" } else { "Applying..." }),
                            true,
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.configure_mobile_gateway(window, cx)
                        })),
                    ),
            )
            .into_any_element(),
        );
        divided_rows(rows).into_any_element()
    }

    fn mobile_search_jumps_to(&self, title: &str, cx: &App) -> bool {
        let query = self.settings_menu_search.read(cx).query().to_owned();
        !query.trim().is_empty()
            && section("mobileDevices").is_some_and(|entry| {
                let found =
                    first_matching_group_index_localized(entry, &query, self.settings_menu_locale);
                found.is_some_and(|index| entry.groups[index].title == title)
            })
    }

    fn render_mobile_link(&self, snapshot: &Value, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.account_mobile_ui;
        let pairing = &state.pairing;
        if let Some(grant) = pairing
            .grant
            .as_ref()
            .filter(|grant| grant.payload().is_some())
        {
            return self.render_pairing_grant(grant, cx);
        }
        let open = state.link_open || self.mobile_search_jumps_to("Link A Device", cx);
        let toggle = native_components::action_button(
            "mobile-link-toggle",
            tr(
                self.settings_menu_locale,
                if open { "Collapse" } else { "Expand" },
            ),
            false,
            false,
        )
        .on_click(cx.listener(move |view, _, _, cx| {
            view.account_mobile_ui.link_open = !open;
            cx.notify();
        }));
        let toggle_row = setting_row(
            tr(self.settings_menu_locale, "Add A New Device"),
            tr(self.settings_menu_locale, "Opens the pairing form."),
            CONTROL_WIDTH,
            toggle,
        )
        .into_any_element();
        if !open {
            return divided_rows(vec![toggle_row]).into_any_element();
        }
        let mut rows = vec![toggle_row];
        let private_network = matches!(
            snapshot["gateway"]["endpointMode"].as_str(),
            Some("lan" | "tailscale" | "netbird")
        );
        if !private_network {
            rows.push(
                setting_row(
                    tr(locale, "Endpoint"),
                    tr(locale, "Optional wss://host:port the phone connects to. Leave empty to use the bind host."),
                    CONTROL_WIDTH,
                    field(&pairing.endpoint),
                )
                .into_any_element(),
            );
        }
        rows.push(
            setting_row(
                tr(locale, "Device Name"),
                tr(locale, "Optional expected name for the new device."),
                CONTROL_WIDTH,
                field(&pairing.name),
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                tr(locale, "Expires In"),
                tr(locale, "Minutes before the offer expires."),
                CONTROL_WIDTH,
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(pairing.minutes.clone()))
                    .child(setting_note("min")),
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                tr(locale, "Generate Pairing QR"),
                tr(locale, "Enables the gateway if it is disabled."),
                CONTROL_WIDTH,
                native_components::action_button(
                    "generate-pairing-qr",
                    tr(
                        locale,
                        if state.busy {
                            "Generating..."
                        } else {
                            "Generate"
                        },
                    ),
                    true,
                    false,
                )
                .disabled(state.busy)
                .on_click(
                    cx.listener(|view, _, window, cx| view.create_mobile_pairing(window, cx)),
                ),
            )
            .into_any_element(),
        );
        divided_rows(rows).into_any_element()
    }

    fn render_pairing_grant(
        &self,
        grant: &PairingGrant,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let step = (320 / (grant.width + 8)).max(2) as f32;
        let size = (grant.width + 8) as f32 * step;
        let qr = div()
            .relative()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .bg(rgb(0xffffff))
            .children(grant.dark_runs.iter().enumerate().flat_map(|(y, runs)| {
                runs.iter().map(move |&(x, len)| {
                    div()
                        .absolute()
                        .left(px((x + 4) as f32 * step))
                        .top(px((y + 4) as f32 * step))
                        .w(px(len as f32 * step))
                        .h(px(step))
                        .bg(rgb(0x000000))
                })
            }));
        let seconds = grant.remaining_seconds();
        let time = format!("{}m {:02}s", seconds / 60, seconds % 60);
        let id = grant.id.clone();
        div()
            .p_4()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(qr)
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr(locale, "Scan with the Alera mobile app")),
            )
            .child(setting_note(grant.endpoint.clone()))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(AGENT_WAITING))
                    .child(tr(locale, "Expires in {time}").replace("{time}", &time)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "cancel-pairing-grant",
                            tr(locale, "Cancel Offer"),
                            false,
                            false,
                        )
                        .disabled(self.account_mobile_ui.busy)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.run_mobile_change("cancel".into(), id.clone(), None, cx)
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "copy-pairing-json",
                            tr(locale, "Copy Pairing JSON"),
                            true,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            let grant = view.account_mobile_ui.pairing.grant.as_ref();
                            let payload = grant.and_then(PairingGrant::payload).map(str::to_owned);
                            if let Some(payload) = payload {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(payload));
                                let message = tr(view.settings_menu_locale, "Copied");
                                view.show_toast(ToastTone::Success, message, cx);
                            }
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "close-pairing-qr",
                            tr(locale, "Close"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.account_mobile_ui.pairing.close();
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    fn render_mobile_offers(&self, snapshot: &Value, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ready = !self.account_mobile_ui.busy;
        let rows = snapshot["activePairings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|offer| {
                let id = offer["id"].as_str()?.to_owned();
                let endpoint = offer["endpoint"].as_str().unwrap_or_default();
                let title = match offer["expectedDeviceName"].as_str() {
                    Some(name) if !name.is_empty() => format!("{name} · {endpoint}"),
                    _ => endpoint.to_owned(),
                };
                let expiry = seconds_until(offer["expiresAt"].as_str()?)
                    .map(|seconds| expiry_label(locale, seconds))
                    .unwrap_or_default();
                let cancel = icon_button(
                    SharedString::from(format!("mobile-cancel-{id}")),
                    UiIcon::Close,
                    tr(locale, "Cancel Offer"),
                    false,
                )
                .disabled(!ready)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.confirm_mobile_change("cancel", id.clone(), "", window, cx)
                }));
                Some(mobile_list_row(title, expiry, AGENT_WAITING, None, cancel).into_any_element())
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            return div()
                .px_4()
                .child(empty_state(
                    tr(locale, "No active offers"),
                    tr(locale, "Generate a pairing QR to link a new device."),
                ))
                .into_any_element();
        }
        divided_rows(rows).into_any_element()
    }

    fn render_mobile_devices(&self, snapshot: &Value, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let devices = snapshot["devices"].as_array().into_iter().flatten();
        let (revoked, paired): (Vec<_>, Vec<_>) =
            devices.partition(|device| !device["revokedAt"].is_null());
        let mut row_of = |device: &Value| {
            let id = device["id"].as_str()?;
            Some(self.render_mobile_device(id, device, cx))
        };
        let mut rows: Vec<gpui::AnyElement> = paired.into_iter().filter_map(&mut row_of).collect();
        let revoked: Vec<gpui::AnyElement> = revoked.into_iter().filter_map(&mut row_of).collect();
        if rows.is_empty() {
            rows.push(
                div()
                    .px_4()
                    .child(empty_state(
                        tr(locale, "No paired devices"),
                        tr(locale, "Link a device to see it here."),
                    ))
                    .into_any_element(),
            );
        }
        if !revoked.is_empty() {
            let open = self.account_mobile_ui.revoked_open;
            let label = tr(locale, "Revoked ({count})");
            let label = label.replace("{count}", &revoked.len().to_string());
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .child(
                        native_components::action_button(
                            "mobile-revoked-toggle",
                            label,
                            false,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.account_mobile_ui.revoked_open = !open;
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            );
            if open {
                rows.extend(revoked);
            }
        }
        let remote = snapshot["connectedRelayDevices"].as_array();
        if let Some(remote) = remote.filter(|devices| !devices.is_empty()) {
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .child(setting_text(
                        tr(locale, "Connected Remote Devices"),
                        tr(locale, "Connected through your Alera account. Disable Remote Access to disconnect these devices."),
                    ))
                    .into_any_element(),
            );
            rows.extend(remote.iter().filter_map(|device| {
                let name = device["displayName"].as_str()?.to_owned();
                let detail = tr(locale, "Connected through relay");
                Some(mobile_list_row(name, detail, MUTED, None, div()).into_any_element())
            }));
        }
        divided_rows(rows).into_any_element()
    }

    fn render_mobile_device(
        &self,
        id: &str,
        device: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.account_mobile_ui;
        let ready = !state.busy;
        let name = device["displayName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let revoked = !device["revokedAt"].is_null();
        let action = |action: &'static str, label: &str, cx: &mut Context<Self>| {
            let (id, name) = (id.to_owned(), name.clone());
            icon_button(
                SharedString::from(format!("mobile-{action}-{id}")),
                UiIcon::Delete,
                tr(locale, label),
                false,
            )
            .disabled(!ready)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.confirm_mobile_change(action, id.clone(), &name, window, cx)
            }))
        };
        let actions = if revoked {
            div().flex().child(action("delete", "Delete Device", cx))
        } else {
            let (edit_id, edit_name) = (id.to_owned(), name.clone());
            div()
                .flex()
                .gap_1()
                .child(
                    icon_button(
                        SharedString::from(format!("mobile-rename-{id}")),
                        UiIcon::Edit,
                        tr(locale, "Rename Device"),
                        false,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let state = &mut view.account_mobile_ui;
                        state.rename_id = Some(edit_id.clone());
                        state
                            .rename_input
                            .update(cx, |input, cx| input.set_query(&edit_name, cx));
                        cx.notify();
                    })),
                )
                .child(action("revoke", "Revoke Device", cx))
        };
        let badge = revoked
            .then(|| native_components::status_tag(tr(locale, "Revoked"), AGENT_WAITING, PANEL));
        let row = mobile_list_row(name, device_detail(locale, device), MUTED, badge, actions);
        let renaming = state.rename_id.as_deref() == Some(id);
        row.when(renaming, |row| row.child(self.render_mobile_rename(id, cx)))
            .into_any_element()
    }

    fn render_mobile_rename(&self, id: &str, cx: &mut Context<Self>) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.account_mobile_ui;
        let id = id.to_owned();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(state.rename_input.clone()))
            .child(
                native_components::action_button(
                    "mobile-rename-cancel",
                    tr(locale, "Cancel"),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.account_mobile_ui.clear_drafts();
                    cx.notify();
                })),
            )
            .child(
                native_components::action_button(
                    "mobile-rename-save",
                    tr(locale, "Rename"),
                    true,
                    false,
                )
                .disabled(state.busy)
                .on_click(cx.listener(move |view, _, window, cx| {
                    let input = view.account_mobile_ui.rename_input.clone();
                    if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                        return;
                    }
                    let name = input.read(cx).query().trim().to_owned();
                    if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                        return;
                    }
                    view.run_mobile_change("rename".into(), id.clone(), Some(name), cx);
                })),
            )
    }
}

fn mobile_list_row(
    title: String,
    detail: String,
    detail_color: u32,
    badge: Option<gpui_kit::component::tag::Tag>,
    actions: impl IntoElement,
) -> gpui::Div {
    div().p_4().flex().flex_col().gap_2().child(
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon(UiIcon::Smartphone, 16.0, MUTED))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .children(badge),
                    )
                    .child(div().text_xs().text_color(rgb(detail_color)).child(detail)),
            )
            .child(actions),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_uses_whole_minutes_then_seconds() {
        assert_eq!(expiry_label(UiLocale::English, -1), "Expired");
        assert_eq!(expiry_label(UiLocale::English, 59), "Expires in 59s");
        assert_eq!(expiry_label(UiLocale::English, 119), "Expires in 1m");
    }

    #[test]
    fn device_detail_includes_ip_added_last_connected_and_revoked() {
        let mut device = serde_json::json!({
            "pairedAt": "2026-01-01T00:00:00Z", "lastSeenAt": null, "revokedAt": null,
        });
        let detail = device_detail(UiLocale::English, &device);
        assert!(detail.contains("IP: Unknown"));
        assert!(detail.contains("Added: 2026-01-"));
        assert!(detail.contains("Last connected: Unknown"));
        device["lastIp"] = "203.0.113.10".into();
        device["lastSeenAt"] = "2026-01-02T00:00:00Z".into();
        let detail = device_detail(UiLocale::English, &device);
        assert!(detail.contains("IP: 203.0.113.10"));
        assert!(detail.contains("Last connected: 2026-01-"));
        device["revokedAt"] = "2026-01-03T00:00:00Z".into();
        assert!(device_detail(UiLocale::English, &device).starts_with("Revoked "));
    }

    #[test]
    fn bind_host_hints_follow_the_address_kind() {
        assert_eq!(bind_host_hint("127.0.0.1"), None);
        assert_eq!(bind_host_hint("localhost"), None);
        assert!(bind_host_hint("0.0.0.0").unwrap().starts_with("Choose"));
        assert!(bind_host_hint("100.64.0.1").unwrap().contains("overlay"));
        assert!(bind_host_hint("192.168.1.2").unwrap().contains("wss://"));
    }

    #[test]
    fn lan_keeps_a_saved_address_that_still_exists() {
        let addresses = ["10.0.0.2".to_owned(), "192.168.1.2".to_owned()];
        assert_eq!(
            lan_host("192.168.1.2", &addresses).as_deref(),
            Some("192.168.1.2")
        );
        assert_eq!(
            lan_host("127.0.0.1", &addresses).as_deref(),
            Some("10.0.0.2")
        );
        assert_eq!(lan_host("127.0.0.1", &[]), None);
    }
}
