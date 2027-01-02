//! GPUI presentation of Classic's Host-owned Agent Quota snapshots.
//! Every query is read-only and performed on the background executor.
use super::*;
use crate::native_spinner::Spinner;
use crate::native_status_bar::StatusBar;
use alera_gpui_desktop::agent_quota::{
    mark_failed_quota_refresh, merge_quota_snapshots, parse_agent_usage_summary,
    parse_quota_snapshots, scoped_quota_refresh, status_bar_account_label, AgentUsageSummary,
    ClaudeExtraUsageProgress, QuotaReading, QuotaSnapshot,
};
use alera_gpui_desktop::agent_status_visual::AgentVisualState;
use alera_gpui_desktop::native_i18n::{tr, tr_message, UiLocale};
use alera_gpui_desktop::usage_profiles::{
    parse_usage_profiles, UsageProfilePanelState, UsageProfileStatus,
};
use alera_gpui_desktop::visual_tokens::{AGENT_WAITING, AGENT_WORKING, FAINT};
use gpui_kit::component::IconName as LucideIcon;
use gpui_kit::component::{
    hover_card::HoverCard, popover::Popover, progress::Progress, Sizable as _,
};
use std::io;
use std::sync::OnceLock;

#[path = "native_quota_unset_ui.rs"]
mod unset_ui;

/// Keep passive hover previews independent from keyboard-focused popovers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum QuotaHoverTarget {
    Overview,
    Account(String),
}

/// Classic `AgentQuotaStatusBarContent` breakpoints and per-density metrics.
#[derive(Clone, Copy, Debug, PartialEq)]
struct QuotaBarDensity {
    collapsed: bool,
    padding: f32,
    icon: f32,
    label: f32,
    gap: f32,
}

impl QuotaBarDensity {
    fn for_width(width: f32) -> Self {
        if width < 1400.0 {
            Self {
                collapsed: width < 500.0,
                padding: 6.0,
                icon: 12.0,
                label: 8.0,
                gap: 4.0,
            }
        } else {
            Self {
                collapsed: false,
                padding: 8.0,
                icon: 14.0,
                label: 9.0,
                gap: 6.0,
            }
        }
    }
}

fn update_quota_hover_target(
    active: &mut Option<QuotaHoverTarget>,
    target: QuotaHoverTarget,
    open: bool,
    pinned: bool,
) -> bool {
    if open && !pinned {
        if active.as_ref() == Some(&target) {
            return false;
        }
        *active = Some(target);
        true
    } else if active.as_ref() == Some(&target) {
        *active = None;
        true
    } else {
        false
    }
}

/// Display provider names as Classic does, instead of Host abbreviations.
/// Unknown providers keep their original identity and artwork lookup.
pub(super) fn classic_agent_display_name(provider: &str) -> &str {
    match provider {
        "agy" => "Antigravity",
        "claude" => "Claude",
        "codex" => "Codex",
        "cursor" => "Cursor",
        "devin" => "Devin",
        "copilot" => "GitHub Copilot",
        "opencode" | "opencode2" => "OpenCode",
        "grok" => "Grok",
        "gemini" => "Gemini",
        "minimax" => "MiniMax",
        "kimi" => "Kimi",
        "zai" => "Z.ai",
        "pi" => "Pi",
        "amp" => "Amp",
        "vibe" => "Mistral Vibe",
        _ => provider,
    }
}

/// Classic uses one animated glyph for a working Agent and colored static
/// status dots for other states. Every step redraws the whole Workbench, which
/// is why `native_spinner` limits how often it turns.
pub(super) fn agent_run_indicator(state: AgentVisualState, size: f32) -> gpui::AnyElement {
    if state == AgentVisualState::Working {
        div()
            .w(px(size))
            .h(px(size))
            .text_color(rgb(state.run_indicator_color()))
            .child(Spinner::new().with_size(px(size)))
            .into_any_element()
    } else {
        div()
            .w(px(size))
            .h(px(size))
            .rounded_full()
            .bg(rgb(state.run_indicator_color()))
            .into_any_element()
    }
}

/// Embed the exact provider artwork already shipped by Classic. Avoid
/// hand-drawn monograms or runtime file paths that break portable builds.
/// Some upstream SVG assets use CSS currentColor, which defaults to black
/// in GPUI's direct SVG renderer; replace just that CSS token for dark UI.
fn light_current_color_icon(
    original: &'static str,
    cache: &'static OnceLock<Vec<u8>>,
) -> &'static [u8] {
    cache
        .get_or_init(|| original.replace("currentColor", "#EAEAEA").into_bytes())
        .as_slice()
}

/// Classic's compact quota gauge, rather than a generic bullet.
fn quota_gauge_icon() -> gpui::AnyElement {
    icon(UiIcon::Gauge, 13.0, MUTED).into_any_element()
}

/// Embed the exact SVG artwork that Classic uses for AgentIdentityIcon.
/// The quota panel and + menu share these static buffers, including corrected
/// currentColor values for dark surfaces; no runtime asset lookup is needed.
pub(super) fn classic_agent_svg_bytes(provider: &str) -> Option<&'static [u8]> {
    match provider {
        "claude" => Some(include_bytes!("../../assets/agents/claude.svg")),
        "codex" => {
            static SVG: OnceLock<Vec<u8>> = OnceLock::new();
            Some(light_current_color_icon(
                include_str!("../../assets/agents/codex.svg"),
                &SVG,
            ))
        }
        "copilot" => {
            static SVG: OnceLock<Vec<u8>> = OnceLock::new();
            Some(light_current_color_icon(
                include_str!("../../assets/agents/copilot.svg"),
                &SVG,
            ))
        }
        "pi" => {
            static SVG: OnceLock<Vec<u8>> = OnceLock::new();
            Some(light_current_color_icon(
                include_str!("../../assets/agents/pi.svg"),
                &SVG,
            ))
        }
        "fx" => {
            static SVG: OnceLock<Vec<u8>> = OnceLock::new();
            Some(light_current_color_icon(
                include_str!("../../assets/agents/fx.svg"),
                &SVG,
            ))
        }
        "grok" => {
            static SVG: OnceLock<Vec<u8>> = OnceLock::new();
            Some(light_current_color_icon(
                include_str!("../../assets/agents/grok.svg"),
                &SVG,
            ))
        }
        "kimi" => Some(include_bytes!("../../assets/agents/kimi.svg")),
        "minimax" => Some(include_bytes!("../../assets/agents/minimax.svg")),
        "zai" => Some(include_bytes!("../../assets/agents/zai.svg")),
        "devin" => Some(include_bytes!("../../assets/agents/devin.svg")),
        "vibe" => Some(include_bytes!("../../assets/agents/vibe.svg")),
        _ => None,
    }
}

/// Shared Classic AgentIdentityIcon artwork for quota panels and Native
/// New Tab menu. Keep SVG/PNG decoding cached and never load assets from disk
/// on each popup open, preserving portable EXE behavior.
pub(super) fn quota_provider_icon(provider: &str, size: f32) -> gpui::AnyElement {
    if let Some(svg) = classic_agent_svg_bytes(provider) {
        // gpui::svg() paints nothing without a tint and flattens brand colors
        // with one, so decode the artwork as an image, once per provider.
        static IMAGES: OnceLock<std::sync::Mutex<HashMap<String, Arc<gpui::Image>>>> =
            OnceLock::new();
        let image = IMAGES
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entry(provider.to_owned())
            .or_insert_with(|| {
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Svg,
                    svg.to_vec(),
                ))
            })
            .clone();
        return gpui::img(image)
            .size(px(size))
            .flex_shrink_0()
            .into_any_element();
    }
    match provider {
        "cursor" => {
            static IMG: OnceLock<Arc<gpui::Image>> = OnceLock::new();
            gpui::img(
                IMG.get_or_init(|| {
                    Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        include_bytes!("../../assets/agents/cursor.png").to_vec(),
                    ))
                })
                .clone(),
            )
            .size(px(size))
            .into_any_element()
        }
        "agy" => {
            static IMG: OnceLock<Arc<gpui::Image>> = OnceLock::new();
            gpui::img(
                IMG.get_or_init(|| {
                    Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        include_bytes!("../../assets/agents/agy.png").to_vec(),
                    ))
                })
                .clone(),
            )
            .size(px(size))
            .into_any_element()
        }
        "amp" => {
            static IMG: OnceLock<Arc<gpui::Image>> = OnceLock::new();
            gpui::img(
                IMG.get_or_init(|| {
                    Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        include_bytes!("../../assets/agents/amp.png").to_vec(),
                    ))
                })
                .clone(),
            )
            .size(px(size))
            .into_any_element()
        }
        "opencode" | "opencode2" => {
            static IMG: OnceLock<Arc<gpui::Image>> = OnceLock::new();
            gpui::img(
                IMG.get_or_init(|| {
                    Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::Png,
                        include_bytes!("../../assets/agents/opencode.png").to_vec(),
                    ))
                })
                .clone(),
            )
            .size(px(size))
            .into_any_element()
        }
        _ => icon(UiIcon::Terminal, size, MUTED).into_any_element(),
    }
}

/// Resolve branding from the same descriptor registry as Classic, without
/// changing the raw Host session identity used by navigation and actions.
fn sidebar_agent_descriptor(
    provider: &str,
) -> Option<&'static alera_core::agent_descriptor::AgentDescriptor> {
    alera_core::agent_descriptor::agent_descriptor(&provider.trim().to_ascii_lowercase())
}

pub(crate) fn sidebar_agent_display_name(provider: &str) -> &str {
    if provider.trim().eq_ignore_ascii_case("terminal") || provider.trim().is_empty() {
        "Terminal"
    } else {
        sidebar_agent_descriptor(provider)
            .map(|descriptor| descriptor.display_name)
            .unwrap_or_else(|| classic_agent_display_name(provider))
    }
}

/// Classic shows a separate AgentIdentityIcon between the status indicator
/// and title. Reserve the icon's entire slot so long summaries, nesting and
/// narrow sidebars cannot shrink it away. Explicitly tint monochrome SVGs
/// through Kit's Icon instead of inheriting the default SVG foreground.
pub(crate) fn sidebar_agent_identity_icon(provider: &str, selected: bool) -> gpui::AnyElement {
    let size = 14.0;
    let color = if selected { TEXT } else { MUTED };
    let normalized = provider.trim().to_ascii_lowercase();
    let brand = sidebar_agent_descriptor(provider)
        .map(|descriptor| descriptor.id)
        .unwrap_or(normalized.as_str());
    let artwork = if let Some(svg) = classic_agent_svg_bytes(brand) {
        gpui_kit::component::Icon::default()
            .data(svg)
            .with_size(px(size))
            .text_color(rgb(match brand {
                "claude" => 0xd97757,
                "vibe" => 0xfa520f,
                _ => color,
            }))
            .into_any_element()
    } else if matches!(brand, "cursor" | "agy" | "opencode" | "opencode2" | "amp") {
        quota_provider_icon(brand, size)
    } else {
        icon(
            if brand == "terminal" || brand.is_empty() {
                UiIcon::Terminal
            } else {
                UiIcon::Bot
            },
            size,
            color,
        )
        .into_any_element()
    };
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(artwork)
        .into_any_element()
}

fn quota_overview_status(loading: bool, failed: bool, has_entries: bool) -> &'static str {
    if loading {
        "Refreshing from the existing Host…"
    } else if failed && !has_entries {
        "Quota unavailable · connect to the existing Runtime Host"
    } else if failed {
        "Last refresh failed; affected readings may be stale"
    } else if !has_entries {
        "No quota data returned from Runtime Host"
    } else {
        "Provider quotas · remaining percent"
    }
}

#[cfg(test)]
mod quota_ui_tests {
    use super::{
        classic_agent_svg_bytes, light_current_color_icon, quota_badge_fill,
        quota_hover_status_label, quota_hover_value_label, quota_lowest_remaining_percent,
        quota_updated_at_label,
        quota_overview_name, quota_overview_name_color, quota_overview_status, quota_pin_icon,
        quota_pin_tooltip, quota_reading_color, quota_remaining_bar_fraction, toggle_unpinned_keys,
        QuotaReading, QuotaSnapshot, UiIcon,
    };
    use alera_gpui_desktop::native_i18n::UiLocale;
    use alera_gpui_desktop::visual_tokens::{
        AGENT_BLOCKED, AGENT_DONE, AGENT_WAITING, ELEVATED, FAINT, TEXT,
    };
    use std::sync::OnceLock;

    #[test]
    fn delayed_hover_close_does_not_clear_newer_account() {
        use super::{update_quota_hover_target, QuotaHoverTarget};
        let a = QuotaHoverTarget::Account("claude:a".into());
        let b = QuotaHoverTarget::Account("codex:b".into());
        let mut active = None;
        assert!(update_quota_hover_target(
            &mut active,
            a.clone(),
            true,
            false
        ));
        assert!(update_quota_hover_target(
            &mut active,
            b.clone(),
            true,
            false
        ));
        assert!(!update_quota_hover_target(&mut active, a, false, false));
        assert_eq!(active, Some(b.clone()));
        assert!(update_quota_hover_target(&mut active, b, false, false));
        assert_eq!(active, None);
    }

    #[test]
    fn pinned_quota_popover_rejects_late_hover_open() {
        use super::{update_quota_hover_target, QuotaHoverTarget};
        let mut active = None;
        assert!(!update_quota_hover_target(
            &mut active,
            QuotaHoverTarget::Overview,
            true,
            true
        ));
        assert_eq!(active, None);
        assert!(update_quota_hover_target(
            &mut active,
            QuotaHoverTarget::Overview,
            true,
            false
        ));
        assert!(!update_quota_hover_target(
            &mut active,
            QuotaHoverTarget::Overview,
            true,
            false
        ));
    }

    #[test]
    fn quota_updated_age_uses_each_reading_time_and_hides_unread_rows() {
        let snapshot = QuotaSnapshot {
            provider: "codex".into(),
            account_id: "default".into(),
            display_name: "Codex".into(),
            status: "stale".into(),
            error: Some("timeout".into()),
            windows: Vec::new(),
            buckets: Vec::new(),
            amounts: Vec::new(),
            data_quality: None,
            updated_at: Some(1_000),
            forecast: None,
            short_forecasts: Vec::new(),
            not_set_up: false,
            rate_limit_reset_credits: None,
        };
        assert_eq!(
            quota_updated_at_label(UiLocale::English, &snapshot, 31_000).as_deref(),
            Some("Updated 30 seconds ago")
        );
        assert_eq!(
            quota_updated_at_label(
                UiLocale::TraditionalChinese,
                &snapshot,
                301_000
            )
            .as_deref(),
            Some("5 分鐘前更新")
        );
        assert_eq!(
            quota_updated_at_label(UiLocale::Japanese, &snapshot, 7_201_000).as_deref(),
            Some("2 時間前に更新")
        );

        let mut unread = snapshot.clone();
        unread.status = "error".into();
        assert_eq!(quota_updated_at_label(UiLocale::English, &unread, 31_000), None);
        unread.status = "ok".into();
        unread.updated_at = Some(0);
        assert_eq!(quota_updated_at_label(UiLocale::English, &unread, 31_000), None);
    }

    #[test]
    fn nested_sidebar_agent_names_match_classic_without_losing_unknown_provider() {
        assert_eq!(super::classic_agent_display_name("agy"), "Antigravity");
        assert_eq!(super::classic_agent_display_name("claude"), "Claude");
        assert_eq!(super::classic_agent_display_name("opencode2"), "OpenCode");
        assert_eq!(
            super::classic_agent_display_name("custom-agent"),
            "custom-agent"
        );
    }

    #[test]
    fn sidebar_brand_uses_classic_descriptors_and_never_guesses_from_titles() {
        use super::{sidebar_agent_descriptor, sidebar_agent_display_name};
        for descriptor in alera_core::agent_descriptor::AGENT_DESCRIPTORS {
            let decorated = format!(" {} ", descriptor.id.to_ascii_uppercase());
            assert_eq!(
                sidebar_agent_descriptor(&decorated).map(|d| d.id),
                Some(descriptor.id)
            );
            assert_eq!(
                sidebar_agent_display_name(&decorated),
                descriptor.display_name
            );
            assert!(
                classic_agent_svg_bytes(descriptor.id).is_some()
                    || matches!(
                        descriptor.id,
                        "cursor" | "agy" | "opencode" | "opencode2" | "amp"
                    )
            );
        }
        assert_eq!(
            sidebar_agent_descriptor(" Antigravity ").map(|d| d.id),
            Some("agy")
        );
        assert_eq!(sidebar_agent_display_name("OpenCode2"), "OpenCode 2");
        assert_eq!(sidebar_agent_display_name(" TERMINAL "), "Terminal");
        assert!(sidebar_agent_descriptor("claude working on a task").is_none());
        assert!(sidebar_agent_descriptor("custom-agent").is_none());
    }

    #[test]
    fn quota_bar_density_follows_classic_breakpoints() {
        assert!(super::QuotaBarDensity::for_width(499.0).collapsed);
        let compact = super::QuotaBarDensity::for_width(1399.0);
        assert!(!compact.collapsed);
        assert_eq!(
            (compact.padding, compact.icon, compact.label, compact.gap),
            (6.0, 12.0, 8.0, 4.0)
        );
        let wide = super::QuotaBarDensity::for_width(1400.0);
        assert_eq!(
            (wide.padding, wide.icon, wide.label, wide.gap),
            (8.0, 14.0, 9.0, 6.0)
        );
    }

    #[test]
    fn status_bar_remaining_colors_follow_classic_thresholds_without_stale_green() {
        let mut reading = QuotaReading {
            label: "W".into(),
            full_label: "Weekly".into(),
            value: "19%".into(),
            remaining_percent: Some(19.0),
            reset: None,
            detail: None,
            order: 1,
        };
        assert_eq!(quota_reading_color("ok", &reading), AGENT_BLOCKED);
        reading.remaining_percent = Some(20.0);
        assert_eq!(quota_reading_color("ok", &reading), AGENT_WAITING);
        reading.remaining_percent = Some(49.0);
        assert_eq!(quota_reading_color("ok", &reading), AGENT_WAITING);
        reading.remaining_percent = Some(50.0);
        assert_eq!(quota_reading_color("ok", &reading), AGENT_DONE);
        assert_eq!(quota_reading_color("stale", &reading), FAINT);
        assert_eq!(quota_reading_color("error", &reading), AGENT_BLOCKED);
        reading.remaining_percent = None;
        assert_eq!(quota_reading_color("ok", &reading), FAINT);
    }

    #[test]
    fn classic_agent_artwork_is_shared_by_installed_menu_and_runtime_profiles() {
        let popup = include_str!("native_popup_ui.rs");
        assert!(popup.contains("branded_agent_popup_item(agent_id.clone(), label)"));
        // The Classic-compatible + menu only lists installed Agents.
        // Managed Profiles retain the same provider artwork in Runtime / Agents.
        assert!(!popup.contains("Host Agent Profiles"));
        let settings = include_str!("native_settings_agent_profiles_render.rs");
        assert!(settings.contains("(\"agent-profile-row\", index)"));
        assert!(settings.contains("agent_descriptor(&row.agent_type)"));
        assert!(settings.contains("native_agent_quota_ui::quota_provider_icon("));
        assert!(popup.contains("PopupMenuItem::new(label).icon(Icon::default().data(svg))"));
        assert!(popup.contains("PopupMenuItem::element"));
        // GPUI Kit inserts a blank xsmall icon in ElementItem rows:
        // compensate exactly once so PNG and SVG icons align with File/Terminal.
        assert!(popup.contains(".ml(px(-16.0))"));

        let artwork = include_str!("native_agent_quota_ui.rs");
        for asset in [
            "agents/codex.svg",
            "agents/claude.svg",
            "agents/copilot.svg",
            "agents/cursor.png",
            "agents/agy.png",
            "agents/opencode.png",
            "agents/pi.svg",
            "agents/amp.png",
            "agents/grok.svg",
            "agents/devin.svg",
            "agents/fx.svg",
        ] {
            assert!(artwork.contains(asset), "missing Classic artwork: {asset}");
        }
        assert!(artwork.contains("\"opencode\" | \"opencode2\""));
        for agent_id in [
            "codex", "claude", "copilot", "grok", "devin", "pi", "fx", "vibe",
        ] {
            let svg = classic_agent_svg_bytes(agent_id)
                .unwrap_or_else(|| panic!("missing native SVG logo for {agent_id}"));
            assert!(svg.starts_with(b"<svg"), "{agent_id} not a standalone SVG");
            assert!(
                !std::str::from_utf8(svg).unwrap().contains("currentColor"),
                "{agent_id} icon would render black on dark menu"
            );
        }
        for agent_id in ["agy", "cursor", "opencode", "opencode2", "amp"] {
            assert!(classic_agent_svg_bytes(agent_id).is_none());
        }
    }

    #[test]
    fn original_codex_svg_current_color_is_converted_for_dark_ui() {
        static SVG: OnceLock<Vec<u8>> = OnceLock::new();
        let result = std::str::from_utf8(light_current_color_icon(
            include_str!("../../assets/agents/codex.svg"),
            &SVG,
        ))
        .unwrap();
        assert!(result.contains("#EAEAEA"));
        assert!(!result.contains("currentColor"));
    }

    #[test]
    fn hover_status_and_overview_name_match_classic() {
        assert_eq!(quota_hover_status_label("ok", None), "Live");
        assert_eq!(
            quota_hover_status_label("ok", Some("estimated")),
            "Estimated"
        );
        assert_eq!(quota_hover_status_label("ok", Some("measured")), "Live");
        assert_eq!(quota_hover_status_label("stale", None), "Stale");
        assert_eq!(quota_hover_status_label("error", None), "Error");
        assert_eq!(quota_hover_status_label("unavailable", None), "Unavailable");
        assert_eq!(quota_overview_name_color("ok"), TEXT);
        assert_eq!(quota_overview_name_color("stale"), FAINT);
        assert_eq!(quota_overview_name_color("error"), AGENT_BLOCKED);
        assert_eq!(quota_overview_name("Claude Code", None), "Claude Code");
        assert_eq!(
            quota_overview_name("Claude Code", Some("Work")),
            "Claude Code Work"
        );
        assert_eq!(quota_overview_name("Codex", Some("  ")), "Codex");
        let snapshot = QuotaSnapshot {
            provider: "claude".into(),
            account_id: "default".into(),
            display_name: String::new(),
            status: "ok".into(),
            error: None,
            windows: vec![
                alera_gpui_desktop::agent_quota::QuotaMetric {
                    label: "5h".into(),
                    used_percent: Some(20.0),
                    resets_at: None,
                    reset_description: None,
                },
                alera_gpui_desktop::agent_quota::QuotaMetric {
                    label: "week".into(),
                    used_percent: Some(40.0),
                    resets_at: None,
                    reset_description: None,
                },
            ],
            buckets: Vec::new(),
            amounts: Vec::new(),
            data_quality: None,
            updated_at: None,
            forecast: None,
            short_forecasts: Vec::new(),
            not_set_up: false,
            rate_limit_reset_credits: None,
        };
        assert_eq!(quota_lowest_remaining_percent(&snapshot), Some(60.0));
        let fill = quota_badge_fill(AGENT_DONE);
        assert_ne!(fill, AGENT_DONE);
        assert_ne!(fill, ELEVATED);
    }

    #[test]
    fn quota_pin_toggle_matches_classic_status_bar_list() {
        assert_eq!(
            toggle_unpinned_keys(&["agy".into(), "codex".into()], "agy"),
            vec!["codex".to_owned()]
        );
        assert_eq!(
            toggle_unpinned_keys(&["codex".into()], "claude:default"),
            vec!["codex".to_owned(), "claude:default".to_owned()]
        );
        assert_eq!(quota_pin_icon(true), UiIcon::Pin);
        assert_eq!(quota_pin_icon(false), UiIcon::PinOff);
        assert_eq!(quota_pin_tooltip(true, false), "Unpin From Status Bar");
        assert_eq!(quota_pin_tooltip(false, false), "Pin To Status Bar");
        assert_eq!(quota_pin_tooltip(true, true), "Shown in status bar");
        assert_eq!(
            quota_pin_tooltip(false, true),
            "Hidden from status bar - available in the quota panel"
        );
    }

    #[test]
    fn quota_usage_bar_fill_follows_classic_remaining_percent() {
        assert_eq!(quota_remaining_bar_fraction(80.0), Some(0.8));
        assert_eq!(quota_remaining_bar_fraction(0.0), Some(0.0));
        assert_eq!(quota_remaining_bar_fraction(100.0), Some(1.0));
        assert_eq!(quota_remaining_bar_fraction(f64::NAN), None);
        assert_eq!(quota_remaining_bar_fraction(-1.0), None);
        let mut reading = QuotaReading {
            label: "5H".into(),
            full_label: "5-hour limit".into(),
            value: "72%".into(),
            remaining_percent: Some(72.4),
            reset: None,
            detail: None,
            order: 0,
        };
        assert_eq!(
            quota_hover_value_label(UiLocale::English, &reading),
            "72% Left"
        );
        reading.remaining_percent = None;
        reading.value = "US$1.00 left".into();
        assert_eq!(
            quota_hover_value_label(UiLocale::English, &reading),
            "US$1.00 left"
        );
    }

    #[test]
    fn missing_host_without_previous_readings_does_not_claim_stale_data() {
        assert!(quota_overview_status(false, true, false).contains("unavailable"));
        assert!(!quota_overview_status(false, true, false).contains("previous readings"));
    }

    #[test]
    fn prior_readings_are_only_stale_after_a_failed_refresh() {
        assert!(quota_overview_status(false, true, true).contains("stale"));
        assert!(quota_overview_status(true, true, true).starts_with("Refreshing"));
        assert!(quota_overview_status(false, false, false).starts_with("No quota data"));
    }
}

fn quota_reading_color(status: &str, reading: &QuotaReading) -> u32 {
    quota_remaining_color(status, reading.remaining_percent)
}

fn quota_remaining_color(status: &str, remaining_percent: Option<f64>) -> u32 {
    match status {
        "stale" => alera_gpui_desktop::visual_tokens::FAINT,
        "ok" => match remaining_percent {
            Some(value) if value.is_finite() && value < 20.0 => AGENT_BLOCKED,
            Some(value) if value.is_finite() && value < 50.0 => AGENT_WAITING,
            Some(value) if value.is_finite() => AGENT_DONE,
            _ => alera_gpui_desktop::visual_tokens::FAINT,
        },
        _ => AGENT_BLOCKED,
    }
}

fn quota_no_reading_label(locale: UiLocale, status: &str) -> String {
    if status == "ok" {
        "-".into()
    } else {
        tr(locale, "Unavailable")
    }
}

fn quota_failure_reason(snapshot: &QuotaSnapshot) -> Option<String> {
    (snapshot.status != "ok")
        .then(|| snapshot.error.clone())
        .flatten()
}

fn quota_updated_at_label(
    locale: UiLocale,
    snapshot: &QuotaSnapshot,
    now_ms: i64,
) -> Option<String> {
    if !matches!(snapshot.status.as_str(), "ok" | "stale") {
        return None;
    }
    let updated_at = snapshot.updated_at.filter(|value| *value > 0)?;
    let elapsed_seconds = now_ms.saturating_sub(updated_at).max(1_000) / 1_000;
    let (key, count) = if elapsed_seconds < 60 {
        if elapsed_seconds == 1 {
            ("Updated 1 second ago", 1)
        } else {
            ("Updated {seconds} seconds ago", elapsed_seconds)
        }
    } else if elapsed_seconds / 60 < 60 {
        let minutes = elapsed_seconds / 60;
        if minutes == 1 {
            ("Updated 1 minute ago", 1)
        } else {
            ("Updated {minutes} minutes ago", minutes)
        }
    } else {
        let hours = elapsed_seconds / 3_600;
        if hours == 1 {
            ("Updated 1 hour ago", 1)
        } else {
            ("Updated {hours} hours ago", hours)
        }
    };
    let value = count.to_string();
    Some(
        tr(locale, key)
            .replace("{seconds}", &value)
            .replace("{minutes}", &value)
            .replace("{hours}", &value),
    )
}

/// Classic hover badge. Ok stays "Live" unless the host marked the sample estimated.
fn quota_hover_status_label(status: &str, data_quality: Option<&str>) -> &'static str {
    if status == "ok" && data_quality == Some("estimated") {
        return "Estimated";
    }
    match status {
        "ok" => "Live",
        "stale" => "Stale",
        "error" => "Error",
        _ => "Unavailable",
    }
}

/// Overview names use the provider color, not the remaining-percent color.
fn quota_overview_name_color(status: &str) -> u32 {
    match status {
        "ok" => TEXT,
        "stale" => FAINT,
        _ => AGENT_BLOCKED,
    }
}

fn quota_overview_name(provider_label: &str, profile: Option<&str>) -> String {
    match profile.map(str::trim).filter(|label| !label.is_empty()) {
        Some(profile) => format!("{provider_label} {profile}"),
        None => provider_label.to_owned(),
    }
}

/// Lowest window or bucket remaining, matching Classic's snapshot badge.
fn quota_lowest_remaining_percent(snapshot: &QuotaSnapshot) -> Option<f64> {
    snapshot
        .windows
        .iter()
        .chain(snapshot.buckets.iter())
        .filter_map(|metric| {
            metric
                .used_percent
                .filter(|value| value.is_finite())
                .map(|used| (100.0 - used).clamp(0.0, 100.0))
        })
        .reduce(f64::min)
}

/// Classic `AleraBadge` fills the status color at alpha 28 over `surfaceElevated`.
fn quota_badge_fill(color: u32) -> u32 {
    const ALPHA: u32 = 28;
    let mix = |channel: u32, base: u32| (channel * ALPHA + base * (255 - ALPHA)) / 255;
    let r = mix((color >> 16) & 0xFF, (ELEVATED >> 16) & 0xFF);
    let g = mix((color >> 8) & 0xFF, (ELEVATED >> 8) & 0xFF);
    let b = mix(color & 0xFF, ELEVATED & 0xFF);
    (r << 16) | (g << 8) | b
}

fn quota_mono_label(size: f32, weight: gpui::FontWeight, color: u32, text: String) -> gpui::Div {
    div()
        .font_family("JetBrains Mono")
        .text_size(px(size))
        .font_weight(weight)
        .text_color(rgb(color))
        .whitespace_nowrap()
        .child(text)
}

fn quota_pin_icon(pinned: bool) -> UiIcon {
    if pinned {
        UiIcon::Pin
    } else {
        UiIcon::PinOff
    }
}

/// Overview copy matches Classic's quota card. Settings copy matches
/// `_QuotaPinButton` beside each provider switch.
fn quota_pin_tooltip(pinned: bool, settings_row: bool) -> &'static str {
    match (settings_row, pinned) {
        (false, true) => "Unpin From Status Bar",
        (false, false) => "Pin To Status Bar",
        (true, true) => "Shown in status bar",
        (true, false) => "Hidden from status bar - available in the quota panel",
    }
}

fn toggle_unpinned_keys(unpinned: &[String], key: &str) -> Vec<String> {
    let mut next = unpinned.to_vec();
    if let Some(index) = next.iter().position(|existing| existing == key) {
        next.remove(index);
    } else {
        next.push(key.to_owned());
    }
    next
}

/// Classic's hover card fills the bar with remaining percent, not used percent.
fn quota_remaining_bar_fraction(remaining_percent: f64) -> Option<f32> {
    (remaining_percent.is_finite() && (0.0..=100.0).contains(&remaining_percent))
        .then_some((remaining_percent / 100.0) as f32)
}

fn quota_hover_value_label(locale: UiLocale, reading: &QuotaReading) -> String {
    match reading.remaining_percent {
        Some(percent) if percent.is_finite() => {
            tr_message(locale, &format!("{}% Left", percent.round() as u32))
        }
        _ => tr_message(locale, &reading.value),
    }
}

/// Use the Kit's accessible, themed four-pixel progress indicator.
fn quota_usage_bar(
    id: impl Into<gpui::ElementId>,
    label: String,
    fraction: f32,
    color: u32,
) -> Progress {
    Progress::new(id)
        .with_size(px(4.0))
        .value(fraction.clamp(0.0, 1.0) * 100.0)
        .color(rgb(color))
        .accessibility_label(label)
}

/// Status bar uses 8px labels. The all-accounts overview uses 9px. Neither draws a bar.
fn quota_inline_reading(
    locale: UiLocale,
    status: &str,
    reading: &QuotaReading,
    label_size: f32,
) -> gpui::AnyElement {
    let color = quota_reading_color(status, reading);
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .child(quota_mono_label(
            label_size,
            gpui::FontWeight::MEDIUM,
            FAINT,
            tr_message(locale, &reading.label),
        ))
        .child(quota_mono_label(
            10.0,
            gpui::FontWeight::SEMIBOLD,
            color,
            tr_message(locale, &reading.value),
        ))
        .into_any_element()
}

fn quota_hover_reading(
    locale: UiLocale,
    index: usize,
    status: &str,
    reading: &QuotaReading,
) -> gpui::AnyElement {
    let color = quota_reading_color(status, reading);
    let fraction = reading
        .remaining_percent
        .and_then(quota_remaining_bar_fraction);
    let reset = reading.reset.clone().map_or_else(
        || tr(locale, "Reset time unavailable"),
        |reset| tr_message(locale, &reset),
    );
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(MUTED))
                        .whitespace_nowrap()
                        .child(tr_message(locale, &reading.full_label)),
                )
                .child(quota_mono_label(
                    11.0,
                    gpui::FontWeight::SEMIBOLD,
                    color,
                    quota_hover_value_label(locale, reading),
                )),
        )
        .when_some(fraction, |column, fraction| {
            column.child(quota_usage_bar(
                ("quota-remaining-progress", index),
                tr_message(locale, &format!("{} remaining", reading.full_label)),
                fraction,
                color,
            ))
        })
        .child(quota_mono_label(
            9.0,
            gpui::FontWeight::NORMAL,
            FAINT,
            reset,
        ))
        .into_any_element()
}

/// The fill tracks actual extra spend (not remaining), like Classic.
/// Unknown or invalid spending/cap does not render this element at all.
fn claude_extra_usage_progress_element(
    locale: UiLocale,
    status: &str,
    progress: &ClaudeExtraUsageProgress,
    reset: Option<&str>,
) -> gpui::AnyElement {
    let used_percentage = progress.spent_amount / progress.limit_amount * 100.0;
    let remaining_percentage = (1.0 - progress.used_fraction as f64) * 100.0;
    let color = quota_remaining_color(status, Some(remaining_percentage));
    div()
        .flex()
        .flex_col()
        .gap_1()
        .mt_1()
        .child(
            div()
                .text_xs()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(TEXT))
                .child(tr(locale, "Extra Usage")),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_xs()
                .child(div().text_color(rgb(MUTED)).child(tr_message(
                    locale,
                    &format!("Used {}", progress.spent_text()),
                )))
                .child(div().text_color(rgb(MUTED)).child(tr_message(
                    locale,
                    &format!("Monthly limit {}", progress.limit_text()),
                ))),
        )
        .child(quota_usage_bar(
            "quota-extra-spend-progress",
            tr(locale, "Monthly extra usage spent"),
            progress.used_fraction,
            color,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_xs()
                .child(
                    div()
                        .text_color(rgb(MUTED))
                        .child(tr_message(locale, &format!("{used_percentage:.2}% used"))),
                )
                .child(div().text_color(rgb(color)).child(tr_message(
                    locale,
                    &format!("{} remaining", progress.remaining_text()),
                ))),
        )
        .when_some(reset, |column, reset| {
            column.child(
                div()
                    .text_xs()
                    .text_color(rgb(FAINT))
                    .child(reset.to_owned()),
            )
        })
        .into_any_element()
}

/// Test-only local preview. Requires BOTH an explicit feature and an
/// environment opt-in in a debug executable; release binaries never
/// substitute fixture percentages for Host-owned measurements.
#[cfg(all(feature = "quota-visual-fixture", debug_assertions))]
fn quota_visual_fixture_enabled() -> bool {
    std::env::var_os("ALERA_GPUI_QUOTA_VISUAL_FIXTURE").is_some()
}

/// Classic's pin / pin-off control. A missing host field still means
/// every row is pinned; the click writes that default through the
/// shared Runtime Host instead of showing a dead label.
pub(super) fn quota_pin_button(
    locale: UiLocale,
    id: impl Into<gpui::ElementId>,
    pin_key: String,
    pinned: bool,
    settings_row: bool,
    owner: gpui::WeakEntity<Workbench>,
) -> gpui::AnyElement {
    let tooltip = tr(locale, quota_pin_tooltip(pinned, settings_row));
    Button::new(id)
        .ghost()
        .compact()
        .w(px(22.0))
        .h(px(22.0))
        .p_0()
        .toggled(pinned)
        .tooltip(tooltip)
        .child(icon(
            quota_pin_icon(pinned),
            12.0,
            if pinned {
                MUTED
            } else {
                alera_gpui_desktop::visual_tokens::FAINT
            },
        ))
        .on_click(move |_, _, cx| {
            let _ = owner.update(cx, |view, cx| {
                view.toggle_quota_pin(pin_key.clone(), cx);
            });
        })
        .into_any_element()
}

/// Pins are a shared setting, so the settings page changes them too.
impl Workbench {
    pub(super) fn quota_unpinned_keys(&self) -> Vec<String> {
        self.settings_extra_values
            .get("agents.quotaUnpinnedKeys")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    fn toggle_quota_pin(&mut self, key: String, cx: &mut Context<Self>) {
        #[cfg(all(feature = "quota-visual-fixture", debug_assertions))]
        if quota_visual_fixture_enabled() {
            let mut unpinned = self.quota_unpinned_keys();
            if unpinned.iter().any(|existing| existing == &key) {
                unpinned.retain(|existing| existing != &key);
            } else {
                unpinned.push(key);
            }
            self.settings_extra_values.insert(
                "agents.quotaUnpinnedKeys".into(),
                serde_json::json!(unpinned),
            );
            cx.notify();
            return;
        }
        if !self.settings_native_profile_migrated || self.runtime_bridge.is_none() {
            self.refresh_shared_desktop_settings(cx);
            self.model.set_status(
                "Quota pins require the shared Runtime Host; refresh after reconnecting",
            );
            cx.notify();
            return;
        }
        let unpinned = toggle_unpinned_keys(&self.quota_unpinned_keys(), &key);
        self.change_shared_desktop_setting(
            "agents.quotaUnpinnedKeys",
            serde_json::json!(unpinned),
            cx,
        );
    }
}

impl StatusBar {
    #[cfg(all(feature = "quota-visual-fixture", debug_assertions))]
    fn refresh_quota_visual_fixture(&mut self, cx: &mut Context<Self>) {
        let payload: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/agent-quotas-visual.json"))
                .expect("fixed test fixture must contain valid JSON");
        self.quota_snapshots = parse_quota_snapshots(&payload)
            .expect("fixed test fixture must have quota snapshot rows");
        self.quota_enabled_order = Some(
            [
                "claude", "codex", "kimi", "grok", "cursor", "agy", "minimax", "zai", "devin",
                "opencode", "vibe",
            ]
            .iter()
            .map(|id| id.to_string())
            .collect(),
        );
        self.quota_error = None;
        self.quota_loading = false;
        self.quota_last_refresh = Instant::now();
        self.quota_hover_target = None;
        self.quota_popover_open = true;
        self.quota_popover_account = (std::env::var("ALERA_GPUI_QUOTA_VISUAL_FIXTURE").as_deref()
            == Ok("agy"))
        .then(|| "agy:default".to_owned());
        // Seed sample unpinned profiles for visual review. This is not
        // persisted and never sent to a Runtime Host.
        self.update_workbench(cx, |view, cx| {
            view.settings_extra_values
                .entry("agents.quotaUnpinnedKeys")
                .or_insert_with(|| serde_json::json!(["claude:work", "grok"]));
            cx.notify();
        });
        cx.notify();
    }

    /// Preserve previously fetched rows on failures; a single-account
    /// refresh cannot drop other provider/account rows.
    pub(super) fn refresh_agent_quotas(
        &mut self,
        force_refresh: bool,
        account: Option<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(all(feature = "quota-visual-fixture", debug_assertions))]
        if quota_visual_fixture_enabled() {
            self.refresh_quota_visual_fixture(cx);
            return;
        }
        if self.quota_loading {
            return;
        }
        let bridge = self.runtime_bridge(cx);
        self.quota_request = self.quota_request.wrapping_add(1);
        let request = self.quota_request;
        self.quota_loading = true;
        self.quota_last_refresh = Instant::now();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let query_account = account.clone();
            let result = cx
                .background_spawn(async move {
                    let bridge = bridge.ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotConnected, "Alera CLI is unavailable")
                    })?;
                    let data = bridge.agent_quota_snapshot(
                        force_refresh,
                        query_account
                            .as_ref()
                            .map(|(provider, _)| provider.as_str()),
                        query_account.as_ref().map(|(_, id)| id.as_str()),
                    )?;
                    let order = bridge.agent_quota_enabled_order().ok();
                    Ok::<_, io::Error>((data, order))
                })
                .await
                .and_then(|(data, order)| {
                    parse_quota_snapshots(&data)
                        .and_then(|snapshots| {
                            scoped_quota_refresh(
                                snapshots,
                                account
                                    .as_ref()
                                    .map(|(provider, id)| (provider.as_str(), id.as_str())),
                            )
                        })
                        .map(|snapshots| (snapshots, order))
                        .map_err(|reason| io::Error::new(io::ErrorKind::InvalidData, reason))
                });
            let _ = view.update(cx, |view, cx| {
                if view.quota_request != request {
                    return;
                }
                view.quota_loading = false;
                match result {
                    Ok((fresh, order)) => {
                        view.quota_snapshots =
                            merge_quota_snapshots(&view.quota_snapshots, fresh, account.is_some());
                        if let Some(order) = order {
                            view.quota_enabled_order = Some(order);
                        }
                        view.quota_error = None;
                        view.read_quota_forecast_history(cx);
                    }
                    Err(error) => {
                        // A failed single-account refresh must never stale
                        // unrelated healthy providers in the status bar.
                        mark_failed_quota_refresh(
                            &mut view.quota_snapshots,
                            account
                                .as_ref()
                                .map(|(provider, id)| (provider.as_str(), id.as_str())),
                        );
                        view.quota_error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Read a Host-owned, secret-free usage summary in a background task.
    /// Selection changes invalidate older requests across all three periods.
    fn refresh_agent_usage(&mut self, days: u8, cx: &mut Context<Self>) {
        if !matches!(days, 7 | 30 | 90)
            || (self.quota_usage_loading && self.quota_usage_days == days)
        {
            return;
        }
        if self.quota_usage_days != days {
            self.quota_usage_summary = None;
        }
        self.quota_usage_profiles.close();
        self.quota_usage_days = days;
        self.quota_usage_loading = true;
        self.quota_usage_error = None;
        self.quota_usage_request = self.quota_usage_request.wrapping_add(1);
        let request = self.quota_usage_request;
        let bridge = self.runtime_bridge(cx);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let bridge = bridge.ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotConnected, "Alera CLI is unavailable")
                    })?;
                    let payload = bridge.agent_usage_summary(days)?;
                    parse_agent_usage_summary(&payload)
                        .map_err(|reason| io::Error::new(io::ErrorKind::InvalidData, reason))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.quota_usage_request != request {
                    return;
                }
                view.quota_usage_loading = false;
                match result {
                    Ok(summary) => {
                        view.quota_usage_summary = Some(summary);
                        view.quota_usage_error = None;
                    }
                    Err(error) => {
                        view.quota_usage_error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn change_quota_hover(&mut self, target: QuotaHoverTarget, open: bool, cx: &mut Context<Self>) {
        if update_quota_hover_target(
            &mut self.quota_hover_target,
            target,
            open,
            self.quota_popover_open,
        ) {
            cx.notify();
        }
    }

    /// A removed or unpinned account's hover state must not retain fast polling.
    pub(super) fn quota_surface_visible(&self) -> bool {
        self.quota_popover_open
            || match self.quota_hover_target.as_ref() {
                Some(QuotaHoverTarget::Overview) => true,
                Some(QuotaHoverTarget::Account(key)) => {
                    alera_gpui_desktop::agent_quota::status_bar_contains_quota(
                        &self.quota_snapshots,
                        self.quota_enabled_order.as_deref(),
                        &self.inputs.unpinned_quotas,
                        key,
                    )
                }
                None => false,
            }
    }

    pub(super) fn render_native_quota_status(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        let density = QuotaBarDensity::for_width(f32::from(window.viewport_size().width));
        let has_data = !self.quota_snapshots.is_empty();
        let empty_status = if self.quota_loading {
            "Refreshing quotas"
        } else if self.quota_error.is_some() {
            "Quota refresh failed"
        } else {
            "No quota data"
        };
        let enabled_count = alera_gpui_desktop::agent_quota::status_bar_quotas(
            &self.quota_snapshots,
            self.quota_enabled_order.as_deref(),
            &[],
        )
        .len();
        let chips = alera_gpui_desktop::agent_quota::status_bar_quotas(
            &self.quota_snapshots,
            self.quota_enabled_order.as_deref(),
            &self.inputs.unpinned_quotas,
        )
        .into_iter()
        .map(|snapshot| {
            let readings = snapshot.readings();
            let account_key = snapshot.key();
            let click_key = account_key.clone();
            let hover_target = QuotaHoverTarget::Account(account_key.clone());
            let active =
                !self.quota_popover_open && self.quota_hover_target.as_ref() == Some(&hover_target);
            let profile_label = status_bar_account_label(snapshot, &self.quota_snapshots);
            let reading_chips = if readings.is_empty() {
                vec![quota_mono_label(
                    10.0,
                    gpui::FontWeight::NORMAL,
                    quota_remaining_color(&snapshot.status, None),
                    quota_no_reading_label(locale, &snapshot.status),
                )
                .into_any_element()]
            } else {
                readings
                    .iter()
                    .map(|reading| {
                        quota_inline_reading(locale, &snapshot.status, reading, density.label)
                    })
                    .collect::<Vec<_>>()
            };
            let trigger = Button::new(format!("native-quota-status-provider-{account_key}"))
                .ghost()
                .compact()
                .rounded(px(0.0))
                .h(px(STATUS_BAR_HEIGHT))
                .flex_shrink_0()
                .px(px(density.padding))
                .py_0()
                .gap_0()
                .border_r_1()
                .border_color(rgb(BORDER))
                .accessibility_label(snapshot.title())
                // One child, so Kit's own gap between Button children stays out.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(quota_provider_icon(&snapshot.provider, density.icon))
                        .children(profile_label.map(|label| {
                            quota_mono_label(
                                density.label,
                                gpui::FontWeight::SEMIBOLD,
                                MUTED,
                                label,
                            )
                            .ml(px(4.0))
                        }))
                        .child(
                            div()
                                .ml(px(6.0))
                                .flex()
                                .items_center()
                                .gap(px(density.gap))
                                .children(reading_chips),
                        ),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.quota_hover_target = None;
                    view.quota_popover_open = true;
                    view.quota_popover_account = Some(click_key.clone());
                    view.quota_usage_open = false;
                    view.quota_usage_profiles.close();
                    cx.notify();
                }));
            // The standard HoverCard owns pointer dwell, delayed dismissal
            // and positioning, without transferring keyboard focus.
            HoverCard::new(format!("native-quota-hover-{account_key}"))
                .anchor(gpui::Anchor::BottomLeft)
                .open_delay(Duration::from_millis(300))
                .close_delay(Duration::from_millis(180))
                .trigger(trigger)
                .appearance(active)
                .on_open_change(cx.listener(move |view, open: &bool, _, cx| {
                    view.change_quota_hover(hover_target.clone(), *open, cx);
                }))
                .when(active, |card| {
                    card.w(px(360.0))
                        .p_0()
                        .child(self.render_native_quota_hover_card(vec![snapshot.clone()], cx))
                })
                .into_any_element()
        })
        .collect::<Vec<_>>();

        let pinned = self.quota_popover_open;
        let account_card = self.quota_popover_account.is_some() && !self.quota_usage_open;
        let overview_hover = !pinned && self.quota_hover_target == Some(QuotaHoverTarget::Overview);
        let overview_trigger = Button::new("native-quota-overview")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .px(px(6.0))
            .py_0()
            .accessibility_label(tr(locale, "Agent quota overview"))
            .map(|button| {
                if density.collapsed {
                    button.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(icon(UiIcon::Bot, 13.0, MUTED))
                            .child(quota_mono_label(
                                10.0,
                                gpui::FontWeight::NORMAL,
                                MUTED,
                                if self.quota_loading {
                                    tr(locale, "Refreshing quotas").into()
                                } else {
                                    tr_message(
                                        locale,
                                        &format!("{enabled_count} agent quotas - Local"),
                                    )
                                },
                            )),
                    )
                } else {
                    button
                        .border_r_1()
                        .border_color(rgb(BORDER))
                        .child(quota_gauge_icon())
                }
            });
        // Keep the interactive Popover mounted at the same anchor even when
        // closed, so programmatic Settings opens and focus restoration work.
        let popup = Popover::new("native-quota-anchored-popover")
            .anchor(gpui::Anchor::BottomLeft)
            .offset(px(0.0))
            .open(pinned)
            .trigger(overview_trigger)
            .w(px(if account_card { 360.0 } else { 380.0 }))
            .max_h(px(480.0))
            .overflow_hidden()
            .p_0()
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                view.quota_hover_target = None;
                view.quota_popover_open = *open;
                view.quota_popover_account = None;
                view.quota_usage_open = false;
                view.quota_usage_profiles.close();
                cx.notify();
            }))
            .when(pinned, |popup| {
                popup.child(if self.quota_usage_open {
                    self.render_native_usage_overview(404.0, cx)
                } else {
                    self.render_native_quota_overview(cx)
                })
            });
        // Hover and click share one gauge. While a click-opened popover is
        // active, the passive wrapper has no visible surface or content.
        let overview = HoverCard::new("native-quota-overview-hover")
            .anchor(gpui::Anchor::BottomLeft)
            .open_delay(Duration::from_millis(300))
            .close_delay(Duration::from_millis(180))
            .trigger(popup)
            .appearance(overview_hover)
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                view.change_quota_hover(QuotaHoverTarget::Overview, *open, cx);
            }))
            .when(overview_hover, |card| {
                card.w(px(380.0))
                    .p_0()
                    .child(self.render_native_quota_overview(cx))
            });
        let refresh = Button::new("native-quota-status-refresh")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .w(px(32.0))
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .p_0()
            .disabled(self.quota_loading)
            .tooltip(if self.quota_loading {
                tr(locale, "Refreshing Quotas")
            } else {
                tr(
                    locale,
                    "Refresh Quotas - Automatically Refreshes Every 5 Minutes",
                )
            })
            .child(if self.quota_loading {
                // Classic spins the refresh glyph itself.
                Spinner::new()
                    .icon(LucideIcon::RefreshCw)
                    .with_size(px(13.0))
                    .color(rgb(FAINT).into())
                    .into_any_element()
            } else {
                icon(UiIcon::Refresh, 13.0, MUTED).into_any_element()
            })
            .on_click(cx.listener(|view, _, _, cx| {
                if !view.quota_loading {
                    view.refresh_agent_quotas(true, None, cx);
                }
            }));
        let bar = div()
            .flex()
            .min_w_0()
            .flex_1()
            .items_center()
            .h(px(STATUS_BAR_HEIGHT));
        if density.collapsed {
            return bar
                .child(div().flex_1().min_w_0().overflow_hidden().child(overview))
                .child(refresh)
                .into_any_element();
        }
        bar.child(
            div()
                .h(px(STATUS_BAR_HEIGHT))
                .flex_shrink_0()
                .px(px(8.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .border_r_1()
                .border_color(rgb(BORDER))
                .child(icon(UiIcon::Server, 13.0, FAINT))
                .child(quota_mono_label(
                    10.0,
                    gpui::FontWeight::NORMAL,
                    MUTED,
                    tr(locale, "Local").into(),
                )),
        )
        .child(overview)
        .child(
            div()
                .id("native-quota-status-scroll")
                .min_w_0()
                .flex_1()
                .h(px(STATUS_BAR_HEIGHT))
                .overflow_x_scroll()
                .flex()
                .items_center()
                .children(chips)
                .children(self.unset_quota_chip(cx))
                .when(!has_data, |row| {
                    row.child(
                        quota_mono_label(
                            10.0,
                            gpui::FontWeight::NORMAL,
                            MUTED,
                            tr(locale, empty_status),
                        )
                        .px(px(8.0)),
                    )
                })
                .child(refresh),
        )
        .into_any_element()
    }

    fn load_native_usage_profiles(&mut self, cx: &mut Context<Self>) {
        let days = self.quota_usage_days;
        let ticket = self.quota_usage_profiles.open();
        let bridge = self.runtime_bridge(cx);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let relay = bridge?.management_relay();
                    let response = relay
                        .request(
                            "usageProfiles",
                            serde_json::json!({"days": days, "includeModels": true}),
                        )
                        // A previous local bridge only accepts the v1 period envelope.
                        .or_else(|_| {
                            relay.request("usageProfiles", serde_json::json!({"days": days}))
                        })
                        .ok()?;
                    parse_usage_profiles(response, days).ok()
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.quota_usage_open
                    && view.quota_usage_days == days
                    && view.quota_usage_profiles.finish(ticket, result)
                {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn native_usage_profiles(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        let state = &self.quota_usage_profiles.state;
        let opened = !matches!(state, UsageProfilePanelState::Closed);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .child(
                native_components::compact_action(
                    "native-usage-profiles-toggle",
                    tr(
                        locale,
                        if opened {
                            "Hide Usage Profiles"
                        } else {
                            "Load Usage Profiles"
                        },
                    ),
                    !self.quota_usage_loading || opened,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if !matches!(
                        view.quota_usage_profiles.state,
                        UsageProfilePanelState::Closed
                    ) {
                        view.quota_usage_profiles.close();
                        cx.notify();
                    } else if view.quota_usage_open && !view.quota_usage_loading {
                        view.load_native_usage_profiles(cx);
                    }
                })),
            )
            .when(matches!(state, UsageProfilePanelState::Loading), |panel| {
                panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "Loading Usage Profiles")),
                )
            })
            .when(
                matches!(state, UsageProfilePanelState::Unavailable),
                |panel| {
                    panel
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "Local usage profiles unavailable")),
                        )
                        .child(
                            native_components::compact_action(
                                "native-usage-profiles-retry",
                                tr(locale, "Refresh"),
                                true,
                            )
                            .on_click(cx.listener(|view, _, _, cx| {
                                if view.quota_usage_open
                                    && matches!(
                                        view.quota_usage_profiles.state,
                                        UsageProfilePanelState::Unavailable
                                    )
                                {
                                    view.load_native_usage_profiles(cx);
                                }
                            })),
                        )
                },
            )
            .when_some(
                match state {
                    UsageProfilePanelState::Loaded(data) => Some(data),
                    _ => None,
                },
                |panel, data| {
                    panel
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(format!("{} / {}", data.since_day, data.until_day)),
                        )
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                            locale,
                            "Numbers follow the local profile order for this result.",
                        )))
                        .when(data.profiles.is_empty(), |panel| {
                            panel
                                .child(div().text_xs().child(tr(locale, "No local usage profiles")))
                        })
                        .children(data.profiles.iter().map(|row| {
                            let label = if row.slot == 0 {
                                tr(locale, "Default Usage Profile").to_owned()
                            } else {
                                format!("{} {}", tr(locale, "Usage Profile"), row.slot)
                            };
                            let metrics = match row.status {
                                UsageProfileStatus::Missing | UsageProfileStatus::Unavailable => {
                                    tr(locale, "Profile data unavailable").to_owned()
                                }
                                UsageProfileStatus::Ok | UsageProfileStatus::Partial => format!(
                                    "{} {} · {} {}",
                                    tr(locale, "Usage Tokens"),
                                    row.tokens,
                                    tr(locale, "Sessions"),
                                    row.sessions
                                ),
                            };
                            let cost = matches!(
                                row.status,
                                UsageProfileStatus::Ok | UsageProfileStatus::Partial
                            )
                            .then(|| {
                                format!(
                                    "{} USD {:.2} · {} {}",
                                    tr(locale, "Known Estimated Cost"),
                                    row.known_cost_usd,
                                    tr(locale, "Unpriced Records"),
                                    row.unpriced_records
                                )
                            });
                            div()
                                .w_full()
                                .p_2()
                                .rounded_sm()
                                .bg(rgb(PANEL))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(quota_provider_icon(row.provider.id(), 16.0))
                                        .child(format!("{} · {label}", row.provider.label())),
                                )
                                .child(div().text_xs().text_color(rgb(MUTED)).child(metrics))
                                .children(cost.map(|label| {
                                    div().text_xs().text_color(rgb(MUTED)).child(label)
                                }))
                                .when(row.status == UsageProfileStatus::Partial, |card| {
                                    card.child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(AGENT_WAITING))
                                            .child(tr(locale, "Profile data is incomplete")),
                                    )
                                })
                        }))
                        .when_some(data.models.as_ref(), |panel, models| {
                            let incomplete = data
                                .profiles
                                .iter()
                                .any(|row| row.status != UsageProfileStatus::Ok);
                            panel
                                .child(div().mt(px(6.0)).text_sm().child(tr(locale, "Model Usage")))
                                .when(incomplete, |panel| {
                                    panel.child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(AGENT_WAITING))
                                            .child(tr(locale, "Model totals may be incomplete")),
                                    )
                                })
                                .when(models.is_empty(), |panel| {
                                    panel.child(
                                        div()
                                            .text_xs()
                                            .child(tr(locale, "No recorded model usage")),
                                    )
                                })
                                .children(models.iter().map(|row| {
                                    div()
                                        .w_full()
                                        .p_2()
                                        .rounded_sm()
                                        .bg(rgb(PANEL))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(quota_provider_icon(row.provider.id(), 16.0))
                                                .child(format!(
                                                    "{} · {}",
                                                    row.provider.label(),
                                                    row.family.label(locale)
                                                )),
                                        )
                                        .child(div().text_xs().text_color(rgb(MUTED)).child(
                                            format!(
                                                "{} {}",
                                                tr(locale, "Usage Tokens"),
                                                row.tokens
                                            ),
                                        ))
                                        .child(div().text_xs().text_color(rgb(MUTED)).child(
                                            tr_message(
                                                locale,
                                                &format!(
                                                    "{} USD {:.2} · {} {}",
                                                    tr(locale, "Known Estimated Cost"),
                                                    row.known_cost_usd,
                                                    tr(locale, "Unpriced Records"),
                                                    row.unpriced_records
                                                ),
                                            ),
                                        ))
                                }))
                        })
                },
            )
            .into_any_element()
    }

    fn usage_activity(&self, usage: &AgentUsageSummary) -> gpui::AnyElement {
        let peak = usage
            .days
            .iter()
            .map(|d| d.tokens)
            .max()
            .unwrap_or(0)
            .max(1);
        let bars =
            usage.days.iter().enumerate().map(|(i, day)| {
                let detail = format!(
                    "{} · {} tokens · USD {:.2}",
                    day.day, day.tokens, day.cost_usd
                );
                let height = if day.tokens == 0 {
                    1.0
                } else {
                    (day.tokens as f32 / peak as f32 * 60.0).max(2.0)
                };
                div()
                    .id(("native-usage-bar", i))
                    .flex_1()
                    .min_w_0()
                    .h(px(62.))
                    .flex()
                    .items_end()
                    .justify_center()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window, cx)
                    })
                    .child(div().w_full().max_w(px(30.)).h(px(height)).bg(rgb(
                        if day.tokens == 0 {
                            BORDER
                        } else {
                            AGENT_WORKING
                        },
                    )))
            });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(if usage.days.len() > 30 { 1. } else { 2. }))
                    .children(bars),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(usage.since_day.clone())
                    .child(usage.until_day.clone()),
            )
            .into_any_element()
    }

    fn render_native_usage_overview(
        &self,
        height: f32,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let loading = self.quota_usage_loading;
        let period = self.quota_usage_days;
        let locale = self.inputs.locale;
        let summary = self.quota_usage_summary.clone();
        let error = self.quota_usage_error.clone();
        let empty = !loading && summary.is_none() && error.is_none();
        div()
            .w_full()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child(tr(locale, "Agent Usage")),
                    )
                    .child(
                        native_components::compact_action(
                            "native-usage-back-to-quotas",
                            tr(locale, "Quotas"),
                            true,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.quota_usage_open = false;
                            view.quota_usage_profiles.close();
                            view.quota_popover_account = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        native_components::compact_action("native-usage-close", "×", true)
                            .tooltip(tr(locale, "Close"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.quota_usage_open = false;
                                view.quota_usage_profiles.close();
                                view.quota_popover_open = false;
                                view.quota_popover_account = None;
                                view.quota_hover_target = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        gpui_kit::component::button::ButtonGroup::new("native-usage-period")
                            .small()
                            .outline()
                            .disabled(loading)
                            .child(
                                Button::new("native-usage-7days")
                                    .label(tr(locale, "7 days"))
                                    .selected(period == 7),
                            )
                            .child(
                                Button::new("native-usage-30days")
                                    .label(tr(locale, "30 days"))
                                    .selected(period == 30),
                            )
                            .child(
                                Button::new("native-usage-90days")
                                    .label(tr(locale, "90 days"))
                                    .selected(period == 90),
                            )
                            .on_click(cx.listener(|view, selected: &Vec<usize>, _, cx| {
                                let days = match selected.as_slice() {
                                    [0] => 7,
                                    [1] => 30,
                                    [2] => 90,
                                    _ => return,
                                };
                                if !view.quota_usage_loading && view.quota_usage_days != days {
                                    view.refresh_agent_usage(days, cx);
                                }
                            })),
                    )
                    .child(
                        native_components::compact_action(
                            "native-usage-refresh",
                            tr(locale, "Refresh"),
                            !loading,
                        )
                        .loading(loading)
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.quota_usage_loading {
                                let days = view.quota_usage_days;
                                view.refresh_agent_usage(days, cx);
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .id("native-usage-scroll")
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(loading, |list| {
                        list.child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "Reading usage from existing Runtime Host…")),
                        )
                    })
                    .children(error.into_iter().map(|message| {
                        div()
                            .text_xs()
                            .text_color(rgb(AGENT_BLOCKED))
                            .child(tr_message(locale, &message))
                    }))
                    .when(empty, |list| {
                        list.child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "No usage data loaded")),
                        )
                    })
                    .child(self.native_usage_profiles(cx))
                    .children(summary.into_iter().map(|usage| {
                        let has_usage = usage.total_tokens > 0;
                        let activity = self.usage_activity(&usage);
                        let cached = usage
                            .cached_input_tokens
                            .zip(usage.cached_percent())
                            .map(|(n, pct)| format!("{n} tokens · {pct:.1}%"));
                        let metrics = [
                            ("Sessions", usage.sessions.map(|n| n.to_string())),
                            ("Cached Input", cached),
                            (
                                "Cache Savings",
                                usage.cache_savings_usd.map(|n| format!("USD {n:.2}")),
                            ),
                        ];
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .p_2()
                                    .rounded_md()
                                    .bg(rgb(PANEL))
                                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                                        "{} – {}",
                                        usage.since_day, usage.until_day
                                    )))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(TEXT))
                                            .child(tr_message(
                                                locale,
                                                &format!(
                                                    "{} tokens · USD {:.2}",
                                                    usage.total_tokens, usage.cost_usd
                                                ),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .child(tr(locale, "Estimated cost only")),
                                    )
                                    .children(metrics.into_iter().filter_map(|(label, value)| {
                                        value.map(|text| {
                                            div()
                                                .flex()
                                                .justify_between()
                                                .text_xs()
                                                .child(
                                                    div()
                                                        .text_color(rgb(MUTED))
                                                        .child(tr(locale, label)),
                                                )
                                                .child(text)
                                        })
                                    }))
                                    .when(self.quota_usage_error.is_some(), |panel| {
                                        panel.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(AGENT_WAITING))
                                                .child(tr(locale, "Showing previous usage")),
                                        )
                                    })
                                    .when(
                                        usage.incomplete_sources || usage.unpriced_records > 0,
                                        |panel| {
                                            panel.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(AGENT_WAITING))
                                                    .child(tr_message(
                                                        locale,
                                                        &format!(
                                                            "{} unpriced records{}",
                                                            usage.unpriced_records,
                                                            if usage.incomplete_sources {
                                                                tr(
                                                                    locale,
                                                                    " · some sources unavailable",
                                                                )
                                                            } else {
                                                                String::new()
                                                            },
                                                        ),
                                                    )),
                                            )
                                        },
                                    ),
                            )
                            .when(!has_usage, |panel| {
                                panel.child(
                                    div().text_xs().text_color(rgb(MUTED)).child(tr(
                                        locale,
                                        "No recorded Agent usage for this period",
                                    )),
                                )
                            })
                            .children(usage.providers.into_iter().enumerate().map(|(i, row)| {
                                div()
                                    .id(("native-usage-provider", i))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .p_2()
                                    .rounded_sm()
                                    .bg(rgb(PANEL))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(quota_provider_icon(&row.provider, 16.0))
                                            .child(row.provider),
                                    )
                                    .child(div().text_xs().text_color(rgb(TEXT)).child(tr_message(
                                        locale,
                                        &format!("{} tokens · USD {:.2}", row.tokens, row.cost_usd),
                                    )))
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Daily Activity")),
                            )
                            .when(has_usage, |panel| panel.child(activity))
                            .children(usage.days.into_iter().rev().enumerate().map(|(i, day)| {
                                div()
                                    .id(("native-usage-day", i))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .px_2()
                                    .py_1()
                                    .child(div().text_xs().text_color(rgb(MUTED)).child(day.day))
                                    .child(div().text_xs().text_color(rgb(TEXT)).child(tr_message(
                                        locale,
                                        &format!("{} tokens · USD {:.2}", day.tokens, day.cost_usd),
                                    )))
                            }))
                    })),
            )
            .into_any_element()
    }

    fn sorted_quota_entries(&self) -> Vec<QuotaSnapshot> {
        let mut entries = self.quota_snapshots.clone();
        entries.sort_by_key(|row| {
            let rank = self
                .quota_enabled_order
                .as_deref()
                .and_then(|order| order.iter().position(|id| id == &row.provider))
                .or_else(|| {
                    [
                        "claude", "codex", "kimi", "grok", "cursor", "agy", "minimax", "zai",
                        "devin", "opencode", "vibe",
                    ]
                    .iter()
                    .position(|id| *id == row.provider)
                })
                .unwrap_or(usize::MAX);
            (rank, row.account_id != "default", row.account_id.clone())
        });
        entries
    }

    fn quota_snapshot_refresh_button(
        &self,
        id: impl Into<gpui::ElementId>,
        loading: bool,
        provider: String,
        account: String,
        owner: gpui::WeakEntity<Self>,
    ) -> gpui::AnyElement {
        let tooltip = if loading {
            "Refreshing Agent"
        } else {
            "Refresh Agent"
        };
        Button::new(id)
            .ghost()
            .compact()
            .flex_shrink_0()
            .w(px(22.0))
            .h(px(22.0))
            .p_0()
            .disabled(loading)
            .tooltip(tr(self.inputs.locale, tooltip))
            .child(icon(
                UiIcon::Refresh,
                13.0,
                if loading { FAINT } else { MUTED },
            ))
            .on_click(move |_, _, cx| {
                if loading {
                    return;
                }
                let _ = owner.update(cx, |view, cx| {
                    view.refresh_agent_quotas(true, Some((provider.clone(), account.clone())), cx);
                });
            })
            .into_any_element()
    }

    /// Gauge hover: one text row per account, pin, and Open Usage. No bars.
    fn render_native_quota_overview(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        let mut entries = self.sorted_quota_entries();
        if let Some(account) = self.quota_popover_account.as_ref() {
            entries.retain(|row| &row.key() == account);
            return self.render_native_quota_hover_card(entries, cx);
        }
        let loading = self.quota_loading;
        let unpinned = &self.inputs.unpinned_quotas;
        let all = self.quota_snapshots.clone();
        let owner = cx.entity().downgrade();
        let unset = self.unset_quota_entries();
        entries.retain(|row| !row.is_unset());
        let empty_message = if entries.is_empty() && unset.is_empty() {
            Some(if loading {
                "Refreshing quotas".to_owned()
            } else {
                self.quota_error
                    .clone()
                    .unwrap_or_else(|| "No quota data".to_owned())
            })
        } else {
            None
        };
        let rows = entries
            .into_iter()
            .enumerate()
            .map(|(index, snapshot)| {
                self.quota_overview_row(index, &snapshot, &all, unpinned, loading, owner.clone())
            })
            .collect::<Vec<_>>();
        div()
            .id("native-quota-overview-scroll")
            .w_full()
            .max_h(px(480.0))
            .overflow_y_scroll()
            .py(px(4.0))
            .flex()
            .flex_col()
            .children(empty_message.map(|message| {
                div()
                    .p(px(12.0))
                    .text_size(px(12.0))
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &message))
            }))
            .children(rows)
            .children(self.unset_quota_section(unset, cx))
            .child(div().h(px(1.0)).w_full().bg(rgb(BORDER)))
            .child(
                div().p(px(8.0)).child(
                    Button::new("native-quota-open-usage")
                        .outline()
                        .w_full()
                        .label(tr(self.inputs.locale, "Open Usage"))
                        .child(quota_gauge_icon())
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.quota_hover_target = None;
                            view.quota_popover_open = true;
                            view.quota_usage_open = true;
                            view.quota_usage_profiles.close();
                            view.quota_popover_account = None;
                            view.refresh_agent_usage(view.quota_usage_days, cx);
                        })),
                ),
            )
            .into_any_element()
    }

    fn quota_overview_row(
        &self,
        index: usize,
        snapshot: &QuotaSnapshot,
        all: &[QuotaSnapshot],
        unpinned: &[String],
        loading: bool,
        owner: gpui::WeakEntity<Self>,
    ) -> gpui::AnyElement {
        let profile = status_bar_account_label(snapshot, all);
        let name = quota_overview_name(snapshot.provider_label(), profile.as_deref());
        let tip = quota_row_tooltip(self.inputs.locale, snapshot, &name);
        let readings = snapshot.readings();
        let reading_chips = if readings.is_empty() {
            vec![quota_mono_label(
                10.0,
                gpui::FontWeight::NORMAL,
                quota_remaining_color(&snapshot.status, None),
                quota_no_reading_label(self.inputs.locale, &snapshot.status),
            )
            .into_any_element()]
        } else {
            readings
                .iter()
                .map(|reading| {
                    quota_inline_reading(self.inputs.locale, &snapshot.status, reading, 9.0)
                })
                .collect::<Vec<_>>()
        };
        let pin_key = snapshot.pin_key();
        let pinned = !unpinned.iter().any(|key| key == &pin_key);
        let forecast = self.quota_forecast_section(
            index,
            snapshot,
            quota_updated_at_label(
                self.inputs.locale,
                snapshot,
                chrono::Utc::now().timestamp_millis(),
            ),
            owner.clone(),
        );
        let row = div()
            .id(("native-quota-overview-row", index))
            .px(px(8.0))
            .py(px(2.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(quota_provider_icon(&snapshot.provider, 14.0))
            .child(
                div()
                    .id(("native-quota-overview-name", index))
                    .min_w_0()
                    .flex_1()
                    .overflow_hidden()
                    .tooltip({
                        let tip = tip.clone();
                        move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                .build(window, cx)
                        }
                    })
                    .child(
                        quota_mono_label(
                            10.0,
                            gpui::FontWeight::SEMIBOLD,
                            quota_overview_name_color(&snapshot.status),
                            name,
                        )
                        .overflow_hidden()
                        .truncate(),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .children(reading_chips),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(self.quota_snapshot_refresh_button(
                        ("native-quota-refresh-account", index),
                        loading,
                        snapshot.provider.clone(),
                        snapshot.account_id.clone(),
                        owner,
                    ))
                    .child(quota_pin_button(
                        self.inputs.locale,
                        ("native-quota-pin-account", index),
                        pin_key,
                        pinned,
                        false,
                        self.workbench.clone(),
                    )),
            );
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(row)
            .children(quota_failure_reason(snapshot).map(|reason| {
                div()
                    .pl(px(28.0))
                    .pr(px(8.0))
                    .text_size(px(11.0))
                    .text_color(rgb(AGENT_WAITING))
                    .child(reason)
            }))
            .children(forecast.map(|section| div().pl(px(28.0)).pr(px(8.0)).child(section)))
            .into_any_element()
    }

    /// Provider-chip hover: remaining bars, status badge, and per-account refresh.
    fn render_native_quota_hover_card(
        &self,
        entries: Vec<QuotaSnapshot>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        if entries.is_empty() {
            return div()
                .p(px(12.0))
                .text_size(px(12.0))
                .text_color(rgb(MUTED))
                .child(tr(locale, "Quota data unavailable"))
                .into_any_element();
        }
        let loading = self.quota_loading;
        let all = self.quota_snapshots.clone();
        let owner = cx.entity().downgrade();
        div()
            .id("native-quota-hover-scroll")
            .w_full()
            .max_h(px(480.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(entries.into_iter().enumerate().map(|(index, snapshot)| {
                let profile = status_bar_account_label(&snapshot, &all);
                let readings = snapshot.readings();
                let extra_progress = snapshot.claude_extra_usage_progress();
                let reset = readings.iter().find_map(|reading| {
                    (reading.label == "Extra")
                        .then_some(reading.reset.as_deref())
                        .flatten()
                        .map(str::to_owned)
                });
                let visible_readings = readings
                    .iter()
                    .filter(|reading| extra_progress.is_none() || reading.label != "Extra")
                    .cloned()
                    .collect::<Vec<_>>();
                let status_color = quota_remaining_color(
                    &snapshot.status,
                    quota_lowest_remaining_percent(&snapshot),
                );
                let status_label =
                    quota_hover_status_label(&snapshot.status, snapshot.data_quality.as_deref());
                let updated_at = quota_updated_at_label(
                    locale,
                    &snapshot,
                    chrono::Utc::now().timestamp_millis(),
                );
                let empty = visible_readings.is_empty() && extra_progress.is_none();
                let forecast = self.quota_forecast_section(
                    index,
                    &snapshot,
                    updated_at.clone(),
                    owner.clone(),
                );
                let empty_message = snapshot
                    .error
                    .clone()
                    .filter(|error| !error.is_empty())
                    .unwrap_or_else(|| "Quota data unavailable".to_owned());
                div()
                    .id(("native-quota-hover-section", index))
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .p(px(12.0))
                    .when(index > 0, |section| {
                        section.border_t_1().border_color(rgb(BORDER_ACTIVE))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(quota_provider_icon(&snapshot.provider, 18.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .text_size(px(14.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgb(TEXT))
                                            .whitespace_nowrap()
                                            .child(snapshot.provider_label().to_owned()),
                                    )
                                    .children(profile.map(|label| {
                                        quota_mono_label(
                                            10.0,
                                            gpui::FontWeight::NORMAL,
                                            MUTED,
                                            label,
                                        )
                                    })),
                            )
                            .child(native_components::status_tag(
                                tr(locale, status_label),
                                quota_badge_fill(status_color),
                                status_color,
                            ))
                            .child(self.quota_snapshot_refresh_button(
                                ("native-quota-refresh-account", index),
                                loading,
                                snapshot.provider.clone(),
                                snapshot.account_id.clone(),
                                owner.clone(),
                            )),
                    )
                    .when_some(updated_at, |section, label| {
                        section.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(MUTED))
                                .child(label),
                        )
                    })
                    .when(empty, |section| {
                        section.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgb(MUTED))
                                .child(tr_message(locale, &empty_message)),
                        )
                    })
                    .when(!empty, |section| {
                        section.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .children(visible_readings.iter().enumerate().map(
                                    |(index, reading)| {
                                        quota_hover_reading(
                                            locale,
                                            index,
                                            &snapshot.status,
                                            reading,
                                        )
                                    },
                                ))
                                .children(extra_progress.iter().map(|progress| {
                                    claude_extra_usage_progress_element(
                                        locale,
                                        &snapshot.status,
                                        progress,
                                        reset.as_deref(),
                                    )
                                })),
                        )
                    })
                    .children(self.codex_reset_panel(index, &snapshot, owner.clone()))
                    .children(forecast)
            }))
            .into_any_element()
    }
}

fn quota_row_tooltip(locale: UiLocale, snapshot: &QuotaSnapshot, name: &str) -> String {
    let mut lines = vec![name.to_owned()];
    let readings = snapshot.readings();
    for reading in &readings {
        let reset = reading.reset.as_deref().unwrap_or("Reset time unavailable");
        if let Some(percent) = reading.remaining_percent.filter(|value| value.is_finite()) {
            lines.push(format!(
                "{}: {}% Left - {}",
                reading.full_label,
                percent.round() as u32,
                reset
            ));
        } else {
            lines.push(format!(
                "{}: {} - {}",
                reading.full_label, reading.value, reset
            ));
        }
    }
    if let Some(error) = snapshot.error.as_ref().filter(|error| !error.is_empty()) {
        lines.push(format!("Error: {error}"));
    } else if readings.is_empty() {
        lines.push("Quota data unavailable".to_owned());
    }
    lines
        .iter()
        .map(|line| tr_message(locale, line))
        .collect::<Vec<_>>()
        .join("\n")
}
