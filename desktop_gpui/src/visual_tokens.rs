//! Flutter desktop shell tokens used by the experimental GPUI renderer.
//! The Flutter source of truth is lib/src/app/theme/alera_tokens.dart.
//! This is visual parity only: do not conflate it with functional parity.

pub const BG: u32 = 0x101010;
pub const PANEL: u32 = 0x202020; // Flutter surfaceVariant.
pub const TOOLBAR: u32 = 0x181818; // Flutter surface.
pub const ELEVATED: u32 = 0x242424;
pub const BORDER: u32 = 0x272727; // Flutter borderSubtle.
pub const BORDER_ACTIVE: u32 = 0x323232; // Flutter border (active tab outline).
pub const TEXT: u32 = 0xf5f5f5;
/// Classic Settings navigation active stripe and section-header pictogram.
pub const ACCENT: u32 = 0xe0e0e0;
pub const MUTED: u32 = 0xa1a1a1;
pub const FAINT: u32 = 0x606060;
pub const ACTIVE: u32 = 0x303030;
/// Behind marked text. The blue of the chats of Classic on the main surface:
/// lighter would make gray text on it hard to read.
pub const SELECTION: u32 = 0x264983;
/// The same in a chat, whose entries have lighter grounds of many colors.
pub const CHAT_SELECTION: u32 = 0x2d5aa8;
// Classic AgentStatusDot uses AleraTokens.info/warning/error/success.
pub const AGENT_WORKING: u32 = 0x60A5FA;
pub const AGENT_WAITING: u32 = 0xF59E0B;
pub const AGENT_BLOCKED: u32 = 0xF87171;
pub const AGENT_DONE: u32 = 0x22C55E;

pub const TOP_BAR_HEIGHT: f32 = 52.0;
pub const SECTION_HEADER_HEIGHT: f32 = 44.0;
pub const STATUS_BAR_HEIGHT: f32 = 30.0;
pub const PROJECTS_SIDEBAR_WIDTH: f32 = 300.0;
/// Classic sidebarCollapsedWidth. The icon rail, with or without the list.
pub const PROJECTS_COLLAPSED_WIDTH: f32 = 52.0;
pub const RIGHT_SIDEBAR_WIDTH: f32 = 315.0;
pub const SIDEBAR_MIN_WIDTH: f32 = 220.0;
pub const SIDEBAR_MAX_WIDTH: f32 = 460.0;
pub const RIGHT_SIDEBAR_MAX_WIDTH: f32 = 1600.0;
pub const MIN_EDITOR_WIDTH: f32 = 360.0;
pub const RESIZE_CHROME: f32 = 14.0;
pub const SIDEBAR_RESIZE_HANDLE_WIDTH: f32 = 6.0;
pub const TAB_STRIP_HEIGHT: f32 = 44.0;
// Classic's tab rows use space16 from the outer pane edge.
pub const TAB_STRIP_LEADING_PADDING: f32 = 16.0;
// Classic keeps an attention-dot slot even without an agent status.
pub const TAB_ATTENTION_DOT_SIZE: f32 = 6.0;
// Classic chip content inset is AleraTokens.space6.
pub const TAB_CHIP_HORIZONTAL_PADDING: f32 = 6.0;
pub const TAB_CLOSE_ICON_SIZE: f32 = 12.0;
pub const TAB_CLOSE_TARGET_SIZE: f32 = 16.0; // Classic: 12px icon + 2px padding on each side.
pub const EDITOR_TOOLBAR_HEIGHT: f32 = 29.0;

/// A New Tab menu contains Agent discovery and optional Host sections, unlike
/// Classic's short two-action picker. Let users see more of the list on large
/// windows, but never make a short viewport scroll its entire menu off-screen.
pub fn new_tab_menu_max_height(viewport_height: f32) -> f32 {
    if !viewport_height.is_finite() || viewport_height <= 0.0 {
        return 320.0;
    }
    (viewport_height - 96.0).max(0.0).min(560.0)
}
// The native Terminal viewport uses a one-pixel top border and pane seams.
// Keep a two-pixel safety margin instead of subtracting an unrelated 14px.
const TERMINAL_VIEWPORT_BORDER_SLACK: f32 = 2.0;

/// GPUI's viewport is its client rectangle, not the external Windows title
/// bar. Reserve exactly the shell/header heights actually rendered so the
/// Host PTY grows to the full available Terminal area.
pub fn usable_workbench_height(
    window_height: f32,
    primary_pinned_row_visible: bool,
    editor_toolbar_visible: bool,
) -> f32 {
    if !window_height.is_finite() {
        return 0.0;
    }
    (window_height
        - TOP_BAR_HEIGHT
        - STATUS_BAR_HEIGHT
        - TAB_STRIP_HEIGHT * (1.0 + f32::from(primary_pinned_row_visible))
        - if editor_toolbar_visible {
            EDITOR_TOOLBAR_HEIGHT
        } else {
            0.0
        }
        - TERMINAL_VIEWPORT_BORDER_SLACK)
        .max(0.0)
}

/// Both stacked panes own their chrome. Divide the available shell
/// rectangle first, then subtract each pane's own header/toolbar. Reversing
/// visual order must not change the geometry of either logical owner.
pub fn mixed_pane_content_heights(
    window_height: f32,
    stacked_split: bool,
    primary_pinned_row: bool,
    secondary_pinned_row: bool,
    editor_toolbar_visible: bool,
) -> (f32, f32) {
    if !stacked_split {
        let height =
            usable_workbench_height(window_height, primary_pinned_row, editor_toolbar_visible);
        return (height, height);
    }
    if !window_height.is_finite() {
        return (0.0, 0.0);
    }
    let allocated =
        (window_height - TOP_BAR_HEIGHT - STATUS_BAR_HEIGHT - TERMINAL_VIEWPORT_BORDER_SLACK)
            .max(0.0)
            / 2.0;
    let primary = (allocated
        - TAB_STRIP_HEIGHT * (1.0 + f32::from(primary_pinned_row))
        - if editor_toolbar_visible {
            EDITOR_TOOLBAR_HEIGHT
        } else {
            0.0
        })
    .max(0.0);
    (
        primary,
        secondary_terminal_render_height(allocated, true, secondary_pinned_row),
    )
}

/// In a side-by-side split both Tab strips sit above the panes. In a
/// stacked split the secondary pane owns an additional 44px (or 88px)
/// header inside its half of the content region.
pub fn secondary_terminal_render_height(
    allocated_pane_height: f32,
    stacked_split: bool,
    secondary_pinned_row: bool,
) -> f32 {
    if !allocated_pane_height.is_finite() {
        return 0.0;
    }
    (allocated_pane_height
        - if stacked_split {
            TAB_STRIP_HEIGHT * (1.0 + f32::from(secondary_pinned_row))
        } else {
            0.0
        })
    .max(0.0)
}

/// Visible primary Terminal dimensions after the *inner* Terminal split.
/// The PTY grid and Windows IME candidate anchor must use the same bounds:
/// passing the unsplit workbench size lets candidates drift into the other pane.
pub fn primary_inner_terminal_render_size(
    pane_width: f32,
    pane_height: f32,
    split_exists: bool,
    side_by_side: bool,
) -> (f32, f32) {
    if !pane_width.is_finite() || !pane_height.is_finite() {
        return (0.0, 0.0);
    }
    let width = pane_width
        / if split_exists && side_by_side {
            2.0
        } else {
            1.0
        };
    let height = pane_height
        / if split_exists && !side_by_side {
            2.0
        } else {
            1.0
        };
    (width.max(0.0), height.max(0.0))
}

/// Each legacy inner Terminal split renders a compact 28px focus header
/// above the secondary VT scroll area, even when panes are side-by-side.
pub const TERMINAL_INNER_SPLIT_HEADER_HEIGHT: f32 = 28.0;

/// Remaining terminal content height after the inner split header.
/// The Host PTY must not be given rows that fit behind that header.
pub fn inner_secondary_terminal_render_height(primary_height: f32, side_by_side: bool) -> f32 {
    if !primary_height.is_finite() {
        return 0.0;
    }
    (primary_height / if side_by_side { 1.0 } else { 2.0 } - TERMINAL_INNER_SPLIT_HEADER_HEIGHT)
        .max(0.0)
}

/// A drag can never make the center unusable or exceed Classic's sidebar
/// preferences. On very small windows, the sidebar keeps its 220px minimum.
pub fn clamp_projects_sidebar_width(requested: f32, viewport: f32, context: f32) -> f32 {
    let max = (viewport - context - MIN_EDITOR_WIDTH - RESIZE_CHROME)
        .max(SIDEBAR_MIN_WIDTH)
        .min(SIDEBAR_MAX_WIDTH);
    requested.clamp(SIDEBAR_MIN_WIDTH, max)
}

/// The icon rail and, unless it is collapsed, the Projects list beside it.
pub fn projects_area_width(collapsed: bool, requested: f32, viewport: f32, context: f32) -> f32 {
    if collapsed {
        return PROJECTS_COLLAPSED_WIDTH;
    }
    PROJECTS_COLLAPSED_WIDTH
        + clamp_projects_sidebar_width(requested, viewport - PROJECTS_COLLAPSED_WIDTH, context)
}

pub fn clamp_context_sidebar_width(requested: f32, viewport: f32, projects: f32) -> f32 {
    let max = (viewport - projects - MIN_EDITOR_WIDTH - RESIZE_CHROME)
        .max(SIDEBAR_MIN_WIDTH)
        .min(RIGHT_SIDEBAR_MAX_WIDTH);
    requested.clamp(SIDEBAR_MIN_WIDTH, max)
}

/// Classic `245f2c317`: keep the right context rail visible on narrow windows
/// that cannot fit the expanded panel beside Projects and the minimum editor,
/// without mutating the user's persisted `right_sidebar_visible` preference.
pub fn context_sidebar_expanded(
    requested_visible: bool,
    viewport: f32,
    projects: f32,
) -> bool {
    if !requested_visible {
        return false;
    }
    if !viewport.is_finite() || !projects.is_finite() {
        return true;
    }
    viewport - projects - MIN_EDITOR_WIDTH - RESIZE_CHROME >= SIDEBAR_MIN_WIDTH
}

#[cfg(test)]
mod tests {
    use super::*;

    // Guard against new Flutter theme changes silently drifting away from
    // the GPUI MVP. The dimensions are from the same AleraTokens definition.
    const FLUTTER: &str = include_str!("../../lib/src/app/theme/alera_tokens.dart");

    #[test]
    fn marked_text_stands_out_and_stays_readable() {
        let light = |color: u32| {
            let part = |shift: u32| {
                let value = f64::from(color >> shift & 0xff) / 255.;
                if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        let contrast = |a: u32, b: u32| {
            let (a, b) = (light(a), light(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for ground in [BG, TOOLBAR, PANEL, ELEVATED] {
            assert!(contrast(SELECTION, ground) > 1.7, "{ground:06x}");
        }
        // The entries of the group chat: 12 % of their color on the surface.
        for ground in [TOOLBAR, PANEL, ELEVATED, 0x202930, 0x29262f, 0x1a2e2c, 0x262729, 0x322717, 0x322323] {
            assert!(contrast(CHAT_SELECTION, ground) > 2., "{ground:06x}");
        }
        assert!(contrast(CHAT_SELECTION, TEXT) > 4.5);
        assert!(contrast(SELECTION, TEXT) > 7. && contrast(SELECTION, MUTED) > 3.);
        let terminal = crate::terminal_theme::theme_for_name("Alera Dark");
        assert_eq!(terminal.selection, SELECTION);
    }

    #[test]
    fn shell_colors_follow_flutter_source_of_truth() {
        for (name, value) in [
            ("bg", BG),
            ("surface", TOOLBAR),
            ("surfaceVariant", PANEL),
            ("surfaceElevated", ELEVATED),
            ("borderSubtle", BORDER),
            ("border", BORDER_ACTIVE),
            ("foreground", TEXT),
            ("foregroundMuted", MUTED),
            ("foregroundFaint", FAINT),
        ] {
            let token = format!("static const Color {name} = Color(0xFF{value:06X});");
            assert!(FLUTTER.contains(&token), "Flutter token drift: {name}");
        }
    }

    #[test]
    fn shell_geometry_follows_flutter_source_of_truth() {
        for (name, value) in [
            ("topBarHeight", TOP_BAR_HEIGHT),
            ("sidebarHeaderHeight", SECTION_HEADER_HEIGHT),
            ("statusBarHeight", STATUS_BAR_HEIGHT),
            ("sidebarDefaultWidth", PROJECTS_SIDEBAR_WIDTH),
            ("sidebarCollapsedWidth", PROJECTS_COLLAPSED_WIDTH),
            ("sidebarMinWidth", SIDEBAR_MIN_WIDTH),
            ("sidebarMaxWidth", SIDEBAR_MAX_WIDTH),
            ("rightSidebarMaxWidth", RIGHT_SIDEBAR_MAX_WIDTH),
            ("rightSidebarMinEditorWidth", MIN_EDITOR_WIDTH),
        ] {
            let token = format!("static const double {name} = {value:.1};");
            assert!(FLUTTER.contains(&token), "Flutter dimension drift: {name}");
        }
        assert!(TAB_STRIP_HEIGHT >= SECTION_HEADER_HEIGHT);
        assert!(RIGHT_SIDEBAR_WIDTH >= 220.0);
    }

    #[test]
    fn classic_tab_chip_attention_dot_precedes_title_and_keeps_its_slot() {
        let classic = include_str!(
            "../../lib/src/features/workbench/presentation/workspace_workbench_tab_chips.dart"
        );
        assert!(classic.contains("dimension: 6"));
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let chip = source
            .split_once("fn render_mixed_tab_chip(")
            .unwrap()
            .1
            .split_once("/// Project both original state owners")
            .unwrap()
            .0;
        let dot = chip.find(".w(px(TAB_ATTENTION_DOT_SIZE))").unwrap();
        let title = chip.find(r#".id(("mixed-tab-title", index))"#).unwrap();
        assert!(
            dot < title,
            "Agent status dot must stay before the tab title"
        );
        assert!(chip.contains(".h(px(TAB_ATTENTION_DOT_SIZE))"));
    }

    // Inspect the actual virtual Agent-row renderer rather than the removed
    // eager Workspace header; keep the checks scoped to that same row.
    fn sidebar_agent_row_source(source: &str) -> &str {
        source
            .split_once("SidebarVirtualKind::Agent { group: group_pos, workspace, agent } => {")
            .expect("virtual sidebar Agent renderer").1
            .split_once("SidebarVirtualKind::Error { group } => {")
            .expect("next virtual row renderer").0
    }

    #[test]
    fn agent_brand_icons_reach_all_split_tabs_and_sidebar_rows() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let chip = source
            .split_once("fn render_mixed_tab_chip(")
            .unwrap()
            .1
            .split_once("fn sync_mixed_tabs(")
            .unwrap()
            .0;
        assert!(chip.contains("tab.verified_agent_brand(host_sessions)"));
        assert!(chip.contains("native_agent_quota_ui::quota_provider_icon("));
        assert!(chip.contains("TAB_ATTENTION_DOT_SIZE"));
        let tab_calls = source
            .split("Self::render_mixed_tab_chip(")
            .skip(1)
            .collect::<Vec<_>>();
        assert_eq!(tab_calls.len(), 6);
        for call in tab_calls {
            assert!(
                call.split_once(')').unwrap().0.contains("&self.terminals.sessions"),
                "All pinned/unpinned Primary/Secondary/stacked Tab paths must use current Host branding",
            );
        }
        let sidebar = sidebar_agent_row_source(include_str!("native_projects_sidebar_render.rs"));
        let brand = sidebar.find("sidebar_agent_identity_icon(&agent_type, selected)").expect("fixed Agent logo");
        let status = sidebar.find("agent_run_indicator(state, 10.0)").expect("status indicator");
        let title = sidebar.find(".child(agent_caption)").expect("agent title");
        assert!(status < brand && brand < title, "Match Classic status → identity → title order");
        let artwork = include_str!("native_agent_quota_ui.rs");
        let identity = artwork.split_once("fn sidebar_agent_identity_icon(").unwrap().1
            .split_once("fn quota_overview_status(").unwrap().0;
        assert!(identity.contains("sidebar_agent_descriptor(provider)"));
        assert!(identity.contains("classic_agent_svg_bytes(brand)"));
        assert!(identity.contains(".text_color(rgb("));
        assert!(identity.contains(".flex_shrink_0()"));
        assert!(identity.contains("quota_provider_icon(brand, size)"));
        assert!(identity.contains("UiIcon::Terminal"));
        assert!(identity.contains("UiIcon::Bot"));
        assert!(sidebar.contains("project-tree-session:{index}:{workspace_id}:{tab_id}:{handle}"));
    }

    #[test]
    fn classic_agent_working_motion_is_limited_to_sidebar_and_compact_tray() {
        let renderer = include_str!("native_agent_quota_ui.rs");
        assert!(renderer.contains("fn agent_run_indicator("));
        assert!(renderer.contains("Spinner::new().with_size(px(size))"));
        assert!(renderer.contains("state.run_indicator_color()"));
        let main = crate::workbench_sources::WORKBENCH_SOURCE;
        let tab = main
            .split_once("fn render_mixed_tab_chip(")
            .unwrap()
            .1
            .split_once("fn sync_mixed_tabs(")
            .unwrap()
            .0;
        // Classic Tab strip uses the blue 6px attention dot, not an
        // independently ticking Spinner per open Tab.
        assert!(tab.contains("TAB_ATTENTION_DOT_SIZE"));
        assert!(!tab.contains("Spinner::new()"));
        assert!(tab.contains(".tooltip(agent_type, locale)"));
        // The title generation feature now includes both the actual tab
        // title and its live Agent tooltip, plus optional job feedback.
        assert!(tab.contains("let mut tab_tooltip_title = agent_tooltip"));
        assert!(tab.contains("tab_tooltip_title.push_str"));
        assert!(tab.contains("tab_tooltip_title.clone()"));
        let sidebar = sidebar_agent_row_source(include_str!("native_projects_sidebar_render.rs"));
        assert!(sidebar.contains("agent_run_indicator("));
        assert!(sidebar.contains("state.tooltip(&agent_type, agent_ui_locale)"));
    }

    #[test]
    fn agent_status_summary_and_host_row_share_live_only_state_colors() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let projects = include_str!("native_projects_sidebar_render.rs");
        // Agent rows must render from the *current* Host
        // inventory, not from the last stale Terminal output or local profile.
        // Classic keeps Agent counts out of the status bar.
        assert!(!source.contains("agent_state_summary"));
        assert!(projects.contains("AgentVisualState::for_session(session, agent_inventory_current)"));
        // Keep the rendered calls, but do not couple this test to rustfmt
        // indentation or whether the helper is namespace-qualified.
        let compact = source.split_whitespace().collect::<String>();
        assert!(!source.contains(r#".id("runtime-tools-toggle")"#));
        assert!(!source.contains(r#".id("terminal-sessions-scroll")"#));
        assert!(projects.contains("project-tree-session:{index}:{workspace_id}:{tab_id}:{handle}"));
        assert!(source.contains("reconcile_current_workspace_sessions"));
        assert!(compact.contains("close_verified_host_tab(target.clone(),false,cx)"));
        assert!(compact.contains("close_verified_host_tab(target.clone(),true,cx)"));
        assert!(source.contains("let inventory_current = !self.terminals.session_list_is_stale();"));
        assert!(source.contains("if is_agent && inventory_current && tab.running"));
        assert!(source.contains("AgentVisualState::from_hook(state, tab.interrupted)"));
        assert!(source.contains("agent_state.map(AgentVisualState::color)"));
        // Status never alters the separate 6px Tab attention slot or the
        // selected Workspace Session row.
        assert!(source.contains(".w(px(TAB_ATTENTION_DOT_SIZE))"));
        // Kit owns row backgrounds. Check the actual session row binding and
        // both theme branches instead of requiring the old hand-painted div.
        let row = sidebar_agent_row_source(include_str!("native_projects_sidebar_render.rs")).split("project-tree-session:{index}:{workspace_id}:{tab_id}:{handle}")
            .nth(1).expect("session row");
        let row = row.split(".on_click(").next().expect("session row chrome");
        assert!(row.contains(".selected(selected)"));
        let sidebar = sidebar_agent_row_source(include_str!("native_projects_sidebar_render.rs"));
        assert!(sidebar.contains("h == &handle && w == &workspace_id && t == &tab_id"));
        assert!(sidebar.contains("view.open_sidebar_agent_tab("));
        let theme = include_str!("native_ui_theme.rs");
        assert!(theme.contains("colors.list_active = rgb(ACTIVE).into();"));
        assert!(theme.contains("colors.accent = rgb(ACTIVE).into();"));
    }

    #[test]
    fn native_delete_and_restore_icons_follow_classic_lucide_registry() {
        let classic = include_str!("../../lib/src/design_system/icons/alera_icons.dart");
        assert!(classic.contains("static const IconData delete = LucideIcons.trash2;"));
        assert!(classic.contains("static const IconData restore = LucideIcons.history;"));
        let native = include_str!("native_ui_icons.rs");
        // GPUI Kit v0.9 calls the Classic trash2 artwork "Trash";
        // its packaged SVG has the same two interior bin strokes.
        assert!(native.contains("UiIcon::Delete => LucideIcon::Trash,"));
        // GPUI Kit lacks a History variant entirely, so embed the actual
        // Classic Lucide stroke paths rather than showing a plain clock.
        assert!(native.contains("UiIcon::History => return None"));
        assert!(native.contains("CLASSIC_HISTORY_SVG"));
        // History and PinOff share the embedded-SVG render branch.
        assert!(native.contains("UiIcon::History => Some(CLASSIC_HISTORY_SVG)"));
        assert!(native.contains(".data(svg)"));
        assert!(native.contains("M12 7v5l4 2"));
    }

    #[test]
    fn classic_tab_rows_keep_sixteen_pixel_leading_gutter_and_compact_close() {
        let classic = include_str!(
            "../../lib/src/features/workbench/presentation/workspace_workbench_tab_strip.dart"
        );
        assert!(classic.contains("const SizedBox(width: AleraTokens.space16)"));
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        for id in [
            "mixed-primary-pinned-tabs-scroll",
            "mixed-tabs-scroll",
            "mixed-secondary-tabs-scroll",
        ] {
            let start = source.find(&format!(r#".id("{id}")"#)).unwrap();
            let style = &source[start..start + 550];
            assert!(
                style.contains(".pl(px(TAB_STRIP_LEADING_PADDING))"),
                "Tab row {id} lacks Classic's leading inset"
            );
        }
        assert!(source.matches("tab_close_button(").count() >= 3);
    }

    #[test]
    fn git_original_and_explorer_preview_tabs_share_classic_chip_padding() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let shell = include_str!("native_components.rs");
        let chrome = shell.split_once("fn tab_chip_shell(").unwrap().1
            .split_once("fn action_button(").unwrap().0;
        assert!(chrome.contains(".px(px(TAB_CHIP_HORIZONTAL_PADDING))"));
        for (outer, inner) in [
            (r#"tab_chip_shell(("git-original-tab", index), active)"#, r#".id(("git-original-tab-select", index))"#),
            (r#"tab_chip_shell(("file-preview-tab", index), selected)"#, r#".id(("file-tab", index))"#),
        ] {
            let tab = source.split_once(outer).unwrap().1;
            let selection = tab.split_once(inner).unwrap().1
                .split_once(".cursor_pointer()").unwrap().0;
            assert!(!selection.contains(".px_1()"), "{inner}: duplicate chip inset");
        }
    }

    #[test]
    fn mixed_tab_chip_matches_classic_six_pixel_inset_and_compact_close_target() {
        let classic = include_str!(
            "../../lib/src/features/workbench/presentation/workspace_workbench_tab_chips.dart"
        );
        assert!(classic.contains("horizontal: AleraTokens.space6,"));
        assert!(classic.contains("padding: EdgeInsets.all(2),"));
        assert!(classic.contains("size: 12,"));
        assert_eq!(TAB_CHIP_HORIZONTAL_PADDING, 6.0);
        assert_eq!(TAB_CLOSE_ICON_SIZE, 12.0);
        assert_eq!(TAB_CLOSE_TARGET_SIZE, 16.0);
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let chip = source
            .split_once("fn render_mixed_tab_chip(")
            .unwrap()
            .1
            .split_once("fn sync_mixed_tabs(")
            .unwrap()
            .0;
        assert!(chip.contains("tab_chip_shell((chip_id, index), selected)"));
        let shell = include_str!("native_components.rs");
        let chrome = shell.split_once("fn tab_chip_shell(").unwrap().1
            .split_once("fn action_button(").unwrap().0;
        assert!(chrome.contains(".px(px(TAB_CHIP_HORIZONTAL_PADDING))"));
        let focus = chip
            .split_once(".id((focus_id, index))")
            .unwrap()
            .1
            .split_once(".cursor_pointer()")
            .unwrap()
            .0;
        assert!(
            !focus.contains(".px_1()"),
            "Nested chip padding makes the icon 8px from the edge instead of Classic 6px"
        );
        assert!(chrome.contains(".h(px(32.0))"));
        assert!(chrome.contains(".mr_2()"));
    }

    #[test]
    fn secondary_tab_blank_space_creates_an_editor_in_both_split_directions() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        // Both side-by-side and stacked secondary panes need the Classic
        // double-click-to-create target, scoped to the secondary pane.
        assert_eq!(source.matches(r#".id("mixed-tabs-empty-area")"#).count(), 1);
        let marker = r#".id("mixed-secondary-tabs-empty-area")"#;
        assert_eq!(source.matches(marker).count(), 2);
        for secondary in source.split(marker).skip(1) {
            let blank_area = secondary.split(".on_drop(").next().unwrap();
            assert!(blank_area.contains("event.click_count() == 2"));
            assert!(blank_area.contains("this.new_editor_in_pane(PaneSlot::Secondary, cx);"));
        }
    }

    #[test]
    fn new_tab_popup_fits_the_client_height_and_shows_more_agents() {
        assert_eq!(new_tab_menu_max_height(1040.0), 560.0);
        assert_eq!(new_tab_menu_max_height(400.0), 304.0);
        assert_eq!(new_tab_menu_max_height(200.0), 104.0);
        assert_eq!(new_tab_menu_max_height(f32::NAN), 320.0);
        let source = include_str!("native_popup_ui.rs");
        let menu = source
            .split_once("pub(super) fn kit_new_tab_menu(")
            .unwrap()
            .1
            .split_once("pub(super) fn kit_pane_actions_menu(")
            .unwrap()
            .0;
        assert!(menu.contains("new_tab_menu_max_height("));
        // Formatting must not affect this structural UX guard.
        let compact = menu.split_whitespace().collect::<String>();
        let file = compact
            .find("PopupMenuItem::new(tr(locale,\"NewFile\"))")
            .unwrap();
        let terminal = compact
            .find("PopupMenuItem::new(tr(locale,\"NewTerminal\"))")
            .unwrap();
        let agent = compact
            .find("branded_agent_popup_item(agent_id.clone(),label)")
            .unwrap();
        assert!(
            file < terminal && terminal < agent,
            "Classic menu item order"
        );
        assert!(compact.contains("view.create_host_terminal_in_pane("));
        assert!(compact.contains("view.prepare_detected_agent_in_pane("));
        // No extra Host-session or Profile-selection step belongs to +.
        // A saved recovery action is allowed only while the Host is unavailable.
        assert!(compact.contains("ifsaved{"));
        assert!(menu.contains(
            "view.terminals.session_list_is_stale() || view.terminals.sessions.is_empty()"
        ));
        for advanced in [
            "Attach running Host session",
            "Host Agent Profiles",
            "Rescan installed agents",
        ] {
            assert!(
                !menu.contains(advanced),
                "{advanced} must live outside New Tab"
            );
        }
        // Pending creation and offline saved-tab recovery are conditional.
        assert!(menu.contains("terminal_create_flow.is_active()"));
        assert!(menu.contains("Pending Host requests"));
        assert!(menu.contains("cancel_host_terminal_confirmation(cx)"));
        let workbench = crate::workbench_sources::WORKBENCH_SOURCE;
        assert_eq!(
            workbench
                .matches(".dropdown_menu(Self::kit_new_tab_menu(")
                .count()
                + include_str!("native_terminal_tab_strip_ui.rs")
                    .matches(".dropdown_menu(Self::kit_new_tab_menu(")
                    .count(),
            3
        );
        assert!(!workbench.contains(r#".id("runtime-host-recovery-actions")"#));
        assert!(menu.contains("view.restore_saved_host_tabs(cx)"));
        assert!(workbench.contains("view.attach_live_terminal_to_pane(&session, &target, cx)"));
    }

    #[test]
    fn git_filter_refreshes_visible_rows_and_project_worktree_options_use_modals() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        // Typing into the real Source Control input must re-render the parent,
        // not merely update the field's own placeholder/text entity.
        assert!(source.contains("cx.observe(&git_filter_input"));
        assert!(source.contains("view.git_selected_changes.clear();"));
        assert!(source.contains("view.git_selected_folders.clear();"));
        assert!(source.contains("view.git_selection_anchor = None;"));
        let git_panel = include_str!("native_right_sidebar/git.rs");
        assert!(git_panel.contains(
            "let git_sidebar_layout = layout_git_sidebar(&git_all_changes, &git_sidebar_options);"
        ));
        assert!(git_panel.contains(".child(git_filter_input)"));
        assert!(source.contains("cx.observe(&explorer_filter_input"));
        assert!(include_str!("native_right_sidebar/explorer.rs")
            .contains("let explorer_filter_active = !explorer_filter_query.is_empty()"));

        let projects = include_str!("native_projects_sidebar_render.rs");
        for expected in [
            "projects-view-options",
            "projects-new-workspace",
            "projects-go-back",
            "projects-go-forward",
            "view.open_sidebar_view_options(window, cx)",
            "view.open_new_sidebar_workspace(",
            ".context_menu(Self::sidebar_project_context_menu(",
            ".context_menu(Self::sidebar_workspace_context_menu(",
            "sidebar_options_modal_open",
        ] {
            assert!(projects.contains(expected), "Missing modal route: {expected}");
        }
        let modal = include_str!("native_project_sidebar_modal_ui.rs");
        for expected in [
            "window.open_dialog(cx",
            ".overlay_closable(true)",
            ".on_ok(|_, _, _| false)",
            "fn render_sidebar_options_dialog",
            "fn add_sidebar_workspace_modal_rows",
            "fn run_sidebar_modal_action",
            "view.submit_sidebar_create(cx)",
            "view.submit_sidebar_rename(cx)",
            "view.create_worktree_in_window(window, cx)",
            "SidebarWorkspaceAction::Remove",
            "SidebarModalAction::Sleep",
            "SidebarWorkspaceAction::DeleteTag",
            "SidebarWorkspaceAction::DeleteSection",
        ] {
            assert!(
                modal.contains(expected),
                "Missing safe modal UX: {expected}"
            );
        }
        let view_options = include_str!("native_sidebar_view_options.rs");
        assert!(view_options.contains("window.open_dialog(cx"));
        assert!(view_options.contains(".title(tr(locale, \"View Options\"))"));
    }
    #[test]
    fn source_control_parity_keeps_commit_editor_without_redundant_git_and_agent_buttons() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let sidebar = concat!(
            include_str!("native_right_sidebar.rs"),
            include_str!("native_right_sidebar/git.rs"),
        );
        for removed in [
            "right-sidebar-history",
            "right-rail-history",
            "git-open-commit-graph-toolbar",
            "git-patch-preview-toggle",
            "git-diff-scroll",
            "git-diff-expand",
        ] {
            assert!(
                !source.contains(removed) && !sidebar.contains(removed),
                "redundant right panel item: {removed}"
            );
        }
        // Keep the intended full-height Graph action in the Commits section,
        // and retain the central diff that opens from a changed-file click.
        assert!(include_str!("native_git_history_sidebar.rs").contains("git-graph-expand-center"));
        assert!(include_str!("native_git_changes_ui.rs").contains("this.open_git_sidebar_file_diff("));
        assert!(source.contains("QuickOpenInput::git_commit_message(cx)"));
        let form = include_str!("native_git_commit_form_ui.rs");
        assert!(form.contains("git-commit-message-field"));
        assert!(form.contains(".child(self.git_commit_input.clone())"));
        assert_eq!(form.matches("\"git-ai-commit-shortcut\"").count(), 1);
        assert!(form.contains("GitSourceControlMenuAction::AiCommitMessage"));

        let inputs = include_str!("quick_open_ui.rs");
        let commit_input = inputs
            .split_once("pub fn git_commit_message(")
            .expect("commit message input constructor")
            .1
            .split_once("pub fn profile_multiline(")
            .expect("dedicated multiline input section")
            .0;
        assert!(commit_input.contains("input.multiline_mode = true;"));
        assert!(commit_input.contains("input.max_input_bytes = alera_gpui_desktop::git_actions::MAX_COMMIT_MESSAGE_BYTES;"));
        assert!(source.contains("self.git_commit_input.read(cx).query()"));
    }
    #[test]
    fn editor_find_bar_does_not_consume_a_row_while_closed() {
        let find_ui = include_str!("editor_find_ui.rs");
        let closed = find_ui
            .split_once("if !self.find.visible {")
            .unwrap()
            .1
            .split_once("let Some(instance) = self.active_tab_instance()")
            .unwrap()
            .0;
        assert!(!closed.contains("Find / Replace"));
        assert!(closed.contains("return div()"));
        assert!(closed.contains(".id(\"editor-find-collapsed\")"));
        assert!(closed.contains(".h(px(0.))") || closed.contains(".h(px(0.0))"));
        assert!(!closed.contains(".child("));
        let editor = include_str!("editor_file_bar_ui.rs");
        assert!(editor.contains(r#""editor-show-find""#));
        assert!(editor.contains("this.show_find(&ShowFind, window, cx)"));
    }

    #[test]
    fn editor_status_is_single_line_but_plaintext_warning_remains_visible() {
        let editor = include_str!("editor_file_bar_ui.rs");
        let status = editor
            .split_once(r#".id("editor-compact-status")"#)
            .unwrap()
            .1
            .split_once(".child(")
            .unwrap()
            .0;
        assert!(status.contains(".whitespace_nowrap()"));
        assert!(status.contains(".truncate()"));
        assert!(status.contains(".tooltip("));
        assert!(editor.contains("RECOVERY_PLAINTEXT_NOTICE"));
    }

    #[test]
    fn sidebar_resize_preserves_editor_space_and_bounds() {
        assert_eq!(clamp_projects_sidebar_width(100.0, 1600.0, 315.0), 220.0);
        assert_eq!(clamp_projects_sidebar_width(900.0, 1600.0, 315.0), 460.0);
        assert_eq!(projects_area_width(true, 300.0, 1600.0, 315.0), 52.0);
        assert_eq!(projects_area_width(false, 300.0, 1600.0, 315.0), 352.0);
        // The rail counts as well when the editor needs the room.
        assert_eq!(projects_area_width(false, 460.0, 1000.0, 315.0), 311.0);
        assert_eq!(clamp_context_sidebar_width(900.0, 1000.0, 300.0), 326.0);
        assert_eq!(clamp_context_sidebar_width(900.0, 2400.0, 300.0), 900.0);
        assert_eq!(clamp_context_sidebar_width(5000.0, 3500.0, 300.0), 1600.0);
    }

    #[test]
    fn narrow_window_collapses_context_panel_to_rail_without_dropping_intent() {
        assert!(!context_sidebar_expanded(false, 1600.0, 300.0));
        assert!(context_sidebar_expanded(true, 1600.0, 300.0));
        // 894 - 300 - 360 - 14 = 220 (exact minimum expanded fit).
        assert!(context_sidebar_expanded(true, 894.0, 300.0));
        assert!(!context_sidebar_expanded(true, 893.0, 300.0));
        // Collapsing Projects frees enough width for Context to expand again.
        assert!(context_sidebar_expanded(true, 700.0, PROJECTS_COLLAPSED_WIDTH));
        assert!(!context_sidebar_expanded(true, 600.0, PROJECTS_COLLAPSED_WIDTH));
    }

    #[test]
    fn projects_rail_reopens_the_same_panel_and_resize_captures_only_expanded_topology() {
        let source = include_str!("native_projects_sidebar_chrome.rs");
        let (handle, rail) = source.split_once("fn render_projects_rail(").unwrap();
        assert!(handle.contains(r#".id("projects-sidebar-resize-handle")"#));
        assert!(handle.contains(".when(self.projects_sidebar_collapsed, |handle| handle.hidden())"));
        assert!(handle.contains(".when(!self.projects_sidebar_collapsed, |divider|"));
        assert!(handle.contains(".inside(HandleEdge::Leading)"));
        assert!(handle.contains(".on_mouse_down(gpui::MouseButton::Left"));
        assert!(handle.contains("side: SidebarResizeSide::Projects"));
        assert!(handle.contains("start_width: this.projects_sidebar_width"));
        assert!(handle.contains("cx.stop_propagation()"));
        assert!(rail.contains(r#".id("projects-sidebar-rail")"#));
        assert!(!rail.contains(".hidden()"), "the rail stays beside the open list");
        assert!(rail.contains(".w(px(PROJECTS_COLLAPSED_WIDTH))"));
        assert!(rail.contains("this.set_projects_sidebar_collapsed(!this.projects_sidebar_collapsed, cx)"));
        for page in ["show_workspace(cx)", "show_group_chat(cx)", "global_agents_button(", "open_automations(window, cx)"] {
            assert!(rail.contains(page), "missing {page}");
        }
        assert!(rail.contains("this.pick_workspace(cx)"));
        assert!(rail.contains("view.open_command_palette(window, cx)"));
        let shortcuts = include_str!("native_workbench_shortcuts.rs");
        assert!(shortcuts.contains("self.set_projects_sidebar_collapsed(!self.projects_sidebar_collapsed, cx)"));
    }

    #[test]
    fn collapsed_panels_stay_hidden_after_flex_display_is_applied() {
        // GPUI Styled::flex() sets display:Flex and silently overrides a
        // previous hidden() (display:None). A GUI smoke test caught both
        // expanded and collapsed project panels on screen together.
        let source = include_str!("native_right_sidebar.rs");
        for id in [
            "native-right-sidebar-scroll",
            "right-sidebar-rail",
            "projects-sidebar-expanded",
        ] {
            let needle = format!(r#".id("{id}")"#);
            let source = if id == "projects-sidebar-expanded" {
                include_str!("native_projects_sidebar_render.rs")
            } else {
                source
            };
            let start = source
                .find(&needle)
                .unwrap_or_else(|| panic!("Missing panel {id}"));
            let region = &source[start + needle.len()..];
            let style = region.split(".child(").next().unwrap_or(region);
            let hidden = style
                .find("|")
                .and_then(|_| style.find(".hidden()"))
                .unwrap_or_else(|| panic!("{id} missing hidden() guard"));
            let flex = style
                .find(".flex()")
                .unwrap_or_else(|| panic!("{id} missing display:Flex"));
            assert!(
                flex < hidden,
                "{id}: .flex() overrides .hidden() when called after it"
            );
        }
    }

    #[test]
    fn search_sidebar_keeps_scope_mutation_behind_replace_guard_and_reuses_snapshot() {
        let source = include_str!("native_workbench_search_render.rs");
        let search = source.split_once(r#".id("right-search-panel")"#).unwrap().1;
        assert!(search.contains(r#".key_context("AleraGpuiSearch")"#));
        assert!(search.contains("this.content_request = this.content_request.wrapping_add(1)"));
        assert!(search.contains("if this.workspace_replace.is_none() && this.content_search_scope != next"));
        assert!(search.contains(".when(self.workspace_replace.is_some(), |button| button.hidden())"));
        assert!(search.contains("self.render_workspace_replace_panel(cx)"));
        assert!(search.contains("self.render_grouped_content_results(content_results, search_generation, content_search_all, cx)"));
        assert!(search.contains(".when(content_no_results, |results|"));
    }

    #[test]
    fn right_sidebar_constructs_only_the_selected_content_panel() {
        let source = include_str!("native_right_sidebar.rs")
            .split_whitespace()
            .collect::<String>();
        for (guard, panel) in [
            ("Explorer", "self.render_explorer_panel(context_width,cx)"),
            ("Search", "self.render_content_search_panel(search_generation,cx)"),
            // References has a specialized panel; Git keeps one panel for
            // every selected repository.
            ("References&&self.semantic_navigation.visible()", "self.render_semantic_navigation(cx)"),
            ("References&&!self.semantic_navigation.visible()", "self.render_references_panel(cx)"),
            ("PullRequests", "self.render_pull_request_panel(cx)"),
            ("Git", "self.render_git_panel(context_width,window,cx)"),
            ("AgentContext", "div().id(\"right-agent-context-panel\")"),
        ] {
            let body = source
                .split_once(&format!(".when(self.right_sidebar_view==RightSidebarView::{guard},|sidebar|"))
                .unwrap_or_else(|| panic!("missing exclusive view construction: {guard}"))
                .1;
            let body = body.trim_start_matches('{');
            assert!(body.starts_with(&format!("sidebar.child({panel}")), "{guard} builds another panel");
            assert_eq!(source.matches(panel).count(), 1, "{panel} is built once");
        }
        let explorer = include_str!("native_right_sidebar/explorer.rs");
        assert!(explorer.contains(".id(\"right-explorer-panel\")"));
        assert!(!explorer.contains(".id(\"right-search-header\")"));
        assert!(include_str!("native_right_sidebar/references.rs").contains(".id(\"right-references-panel\")"));
        assert!(include_str!("native_workbench_search_render.rs").contains(".id(\"right-search-panel\")"));
        let git = include_str!("native_right_sidebar/git.rs");
        assert!(git.contains(".id(\"right-git-panel\")"));
        assert!(git.contains("let sidebar_history = (self.right_sidebar_visible && git_active)"));
        assert!(git.contains(".children(sidebar_history)"));
        assert!(include_str!("native_git_history_sidebar.rs").contains(".id(\"git-graph-panel\")"));
        assert!(!crate::workbench_sources::WORKBENCH_SOURCE.contains(".id(\"git-graph-controls\")"));
    }

    #[test]
    fn expanded_project_sidebar_keeps_bot_index_above_projects_without_replacing_the_tree() {
        let source = include_str!("native_projects_sidebar_render.rs");
        let brand = source.find(r#".id("projects-brand-header")"#).unwrap();
        let bots = source.find(".child(self.render_projects_bots(cx))").unwrap();
        let search = source.find(r#".id("projects-sidebar-search")"#).unwrap();
        let projects = source.find(r#".id("project-tree-panel")"#).unwrap();
        assert!(brand < bots && bots < search && search < projects);
    }

    #[test]
    fn sidebars_keep_width_when_center_contains_long_content() {
        // Without shrink=0, a long terminal line or tab label can squeeze
        // the right sidebar down to a sliver and place the remainder offscreen.
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        for id in [
            "native-right-sidebar-scroll",
            "right-sidebar-rail",
            "right-sidebar-resize-handle",
            "projects-sidebar-expanded",
            "projects-sidebar-rail",
            "projects-sidebar-resize-handle",
        ] {
            let needle = format!(r#".id("{id}")"#);
            let source = if matches!(id, "native-right-sidebar-scroll" | "right-sidebar-rail") {
                include_str!("native_right_sidebar.rs")
            } else if id == "projects-sidebar-expanded" {
                include_str!("native_projects_sidebar_render.rs")
            } else if matches!(id, "projects-sidebar-rail" | "projects-sidebar-resize-handle") {
                include_str!("native_projects_sidebar_chrome.rs")
            } else {
                source
            };
            let start = source
                .find(&needle)
                .unwrap_or_else(|| panic!("Missing panel {id}"));
            let region = &source[start + needle.len()..];
            let style = region.split(".child(").next().unwrap_or(region);
            assert!(
                style.contains(".flex_shrink_0()"),
                "{id} must not shrink in the shell row"
            );
        }
    }

    #[test]
    fn settings_placeholder_refresh_cannot_reset_active_category_scroll() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let observer = source
            .split_once("cx.observe(&settings_menu_search")
            .expect("Settings search observer")
            .1
            .split_once("let settings_shortcut_search =")
            .expect("Settings shortcut field")
            .0;
        let unchanged = observer
            .find("if view.settings_menu_last_query == query")
            .expect("unchanged search query must short-circuit the observer");
        let scroll = observer
            .find("settings_catalog_scroll.scroll_to_item")
            .expect("typing a new query still jumps to the matching group");
        assert!(unchanged < scroll, "guard must run before scroll");
        assert!(observer.contains("view.settings_menu_last_query = query.clone();"));
    }

    #[test]
    fn terminal_full_width_uses_one_background_for_viewport_and_gutters() {
        // A Classic Terminal theme may be light or dark. The shell and
        // every split gutter must inherit the active Terminal palette, not
        // accidentally fall back to the fixed dark Workbench canvas.
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        assert!(source.contains("terminal::terminal_theme_from_shared("));
        assert!(source.contains("terminal_theme_bg = terminal_theme.background"));
        let pane = source
            .split_once(r#".id("mixed-primary-pane")"#)
            .unwrap()
            .1
            .split_once(".child(")
            .unwrap()
            .0;
        assert!(pane.contains(".min_w_0()"));
        assert!(pane.contains("pane.bg(rgb(terminal_theme_bg))"));
        let outer = source
            .split_once(".child(if has_terminal_preview {")
            .unwrap()
            .1
            .split_once(".child(if terminal_is_vt {")
            .unwrap()
            .0;
        assert!(outer.contains(".bg(rgb(terminal_theme_bg))"));
        assert!(!outer.contains(".bg(rgb(BG))"));
        let viewport = source
            .split_once(r#".id("terminal-colored-grid")"#)
            .unwrap()
            .1
            .split_once(".children(terminal_screen_rows")
            .unwrap()
            .0;
        assert!(viewport.contains(".flex_1()"));
        assert!(viewport.contains(".min_w_0()"));
        assert!(viewport.contains(".bg(rgb(terminal_theme_bg))"));
        let secondary = source
            .split_once(r#".id("mixed-secondary-content")"#)
            .unwrap()
            .1
            .split_once(".child(if let Some(rows)")
            .unwrap()
            .0;
        assert!(secondary.contains(".bg(rgb(terminal_theme_bg))"));
    }

    #[test]
    fn inner_terminal_header_keeps_its_reserved_height_and_truncates_long_titles() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let focus = include_str!("native_workbench_terminal_render.rs")
            .split_once(r#".id("terminal-secondary-focus")"#)
            .unwrap()
            .1
            .split_once(".on_click(")
            .unwrap()
            .0;
        assert!(focus.contains(".h(px(TERMINAL_INNER_SPLIT_HEADER_HEIGHT))"));
        assert!(
            focus.contains(".flex_shrink_0()"),
            "focus header must not shrink below PTY-reserved 28px"
        );
        assert!(
            focus.contains(".flex()") && focus.contains(".items_center()"),
            "focus text must be vertically centered"
        );
        assert!(
            focus.contains(".min_w_0()"),
            "focus header must fit narrow split widths"
        );
        let title = focus.split_once(".id(\"terminal-secondary-focus-label\")")
            .expect("secondary pane title").1
            .split_once(".child(format!(").expect("title text").0;
        assert!(
            title.contains(".flex_1()") && title.contains(".min_w_0()") && title.contains(".truncate()"),
            "long Terminal titles must truncate inside the split"
        );
        let transcript = source
            .split_once(r#".id("terminal-output-scroll")"#)
            .unwrap()
            .1
            .split_once(".child(self.render_terminal_transcript(primary_transcript_target,")
            .unwrap()
            .0;
        assert!(
            transcript.contains(".min_h_0()"),
            "scrollable transcript must shrink with split height"
        );
        assert!(transcript.contains(".bg(rgb(terminal_theme_bg))"));
    }

    #[test]
    fn inner_terminal_split_preserves_vt_ansi_styling_in_secondary_pane() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let secondary_source = source
            .split_once("let terminal_secondary_output =")
            .unwrap()
            .1
            .split_once("let terminal_split_exists =")
            .unwrap()
            .0;
        // Inspect the logical expression, not rustfmt's line wrapping.
        let normalized: String = secondary_source
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        assert!(
            normalized.contains("TerminalViewMode::Screen=>Some(tab.screen.styled_rows_with_cursor(")
                && normalized.contains("self.native_settings.terminal_show_code_block_copy_button"),
            "legacy second Terminal must read styled VT rows, not only plain screen contents"
        );
        assert!(normalized.contains("TerminalViewMode::Transcript=>None"));
        let view = include_str!("native_workbench_terminal_render.rs")
            .split_once(r#".id("terminal-secondary-scroll")"#)
            .unwrap()
            .1
            .split_once("fn render_terminal_transcript(").unwrap().0;
        assert!(
            view.contains(".child(if let Some(rows) = styled_rows"),
            "legacy inner Terminal must render colored rows in Screen mode"
        );
        assert!(view.contains("native_terminal_grid_ui::row_with_hit("));
        assert!(!view.contains("gpui::StyledText::new(row.text)"));
        let renderer = include_str!("native_terminal_grid_ui.rs");
        assert!(renderer.contains("for span in &row.spans"));
        assert!(renderer.contains("style.bg"));
        assert!(renderer.contains("cell_style.bold.then_some(FontWeight::BOLD)"));
        assert!(renderer.contains("cell.column"));
        assert!(
            view.contains("self.render_terminal_transcript(Some(transcript_target), \"inner-split-transcript\", cx)"),
            "legacy inner Terminal must retain plain Transcript mode"
        );
        let transcript = include_str!("native_workbench_terminal_render.rs")
            .split_once("fn render_terminal_transcript(").unwrap().1;
        assert!(transcript.contains("self.terminals.index_for_context(&target)?"));
        assert!(transcript.contains(".transcript_page()"));
        assert!(transcript.contains(".overflow_x_scroll().overflow_y_scroll()"));
        assert!(transcript.contains("page.text"));
    }

    #[test]
    fn terminal_preview_keeps_three_transcript_surfaces_and_exact_pointer_identity() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        for surface in ["primary-transcript", "inner-split-transcript", "mixed-secondary-transcript"] {
            let renderer = if surface == "inner-split-transcript" {
                include_str!("native_workbench_terminal_render.rs")
            } else { source };
            assert!(renderer.contains(&format!("{surface:?}")));
        }
        let preview = include_str!("native_workbench_terminal_render.rs")
            .split_once(r#".id("terminal-secondary-preview")"#).unwrap().1
            .split_once("fn render_terminal_transcript(").unwrap().0;
        assert!(preview.contains("this.legacy_preview_target_is_current(&focus_target)"));
        assert!(preview.contains("this.legacy_preview_frame_is_current(&down_target,preview_dimensions)"));
        assert!(preview.contains("this.legacy_preview_frame_is_current(&wheel_target,preview_dimensions)"));
        assert!(preview.contains(".on_mouse_up_out(gpui::MouseButton::Left"));
        assert!(preview.contains("this.terminals.context_target_is_live(target)"));
    }

    #[test]
    fn legacy_terminal_inner_split_has_directional_seam_and_full_bleed_background() {
        // The inner Terminal split is distinct from mixed Workbench panes.
        // Both views must inherit the same VT canvas even with long output.
        let source = include_str!("native_workbench_terminal_render.rs");
        let preview = source
            .split_once(r#".id("terminal-secondary-preview")"#)
            .unwrap()
            .1
            .split_once(".child(div()")
            .unwrap()
            .0;
        assert!(preview.contains(".min_w_0()"));
        assert!(preview.contains(".bg(rgb(terminal_theme_bg))"));
        assert!(preview.contains(".when(terminal_split_horizontal, |pane| pane.border_l_1())"));
        assert!(preview.contains(".when(!terminal_split_horizontal, |pane| pane.border_t_1())"));
        let secondary_scroll = source
            .split_once(r#".id("terminal-secondary-scroll")"#)
            .unwrap()
            .1
            .split_once(".child(if let Some(rows) = styled_rows")
            .unwrap()
            .0;
        assert!(secondary_scroll.contains(".min_w_0()"));
        assert!(secondary_scroll.contains(".bg(rgb(terminal_theme_bg))"));
        assert!(secondary_scroll.contains(".px(px(terminal_appearance.padding_x))"));
        assert!(secondary_scroll.contains(".py(px(terminal_appearance.padding_y))"));
    }

    #[test]
    fn split_pane_headers_and_terminal_seams_match_split_direction() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        for id in ["mixed-workbench-tab-strip", "mixed-secondary-toolbar"] {
            let needle = format!(r#".id("{id}")"#);
            let mut found = 0;
            for row in source.split(&needle).skip(1) {
                let style = row.split(".child(").next().unwrap_or(row);
                assert!(
                    style.contains(".h(px(TAB_STRIP_HEIGHT))"),
                    "{id}: row height drift"
                );
                assert!(
                    style.contains(".items_center()"),
                    "{id}: row alignment drift"
                );
                found += 1;
            }
            assert!(found > 0);
        }
        let secondary = source
            .split_once(r#".id("mixed-secondary-pane")"#)
            .unwrap()
            .1
            .split_once(".child(if mixed_split_horizontal {")
            .unwrap()
            .0;
        for (condition, seam) in [
            (
                "mixed_split_horizontal && !mixed_secondary_first",
                "border_l_1",
            ),
            (
                "mixed_split_horizontal && mixed_secondary_first",
                "border_r_1",
            ),
            (
                "!mixed_split_horizontal && !mixed_secondary_first",
                "border_t_1",
            ),
            (
                "!mixed_split_horizontal && mixed_secondary_first",
                "border_b_1",
            ),
        ] {
            assert!(secondary.contains(&format!(".when({condition}, |pane| pane.{seam}())")));
        }
        let vt = source
            .split_once(r#".id("mixed-secondary-content")"#)
            .unwrap()
            .1
            .split_once(".key_context(")
            .unwrap()
            .0;
        assert!(vt.contains(".when(mixed_split_horizontal, |panel| panel.border_t_1())"));
        assert!(vt.contains(".bg(rgb(terminal_theme_bg))"));
    }

    #[test]
    fn terminal_viewport_fits_real_shell_chrome_and_pinned_tabs() {
        assert_eq!(usable_workbench_height(800.0, false, false), 672.0);
        assert_eq!(usable_workbench_height(800.0, true, false), 628.0);
        assert_eq!(usable_workbench_height(800.0, false, true), 643.0);
        assert_eq!(usable_workbench_height(800.0, true, true), 599.0);
        assert_eq!(usable_workbench_height(f32::NAN, false, false), 0.0);
        assert_eq!(usable_workbench_height(20.0, false, false), 0.0);
    }

    #[test]
    fn secondary_terminal_height_subtracts_only_its_actual_stacked_header() {
        assert_eq!(secondary_terminal_render_height(300.0, false, false), 300.0);
        assert_eq!(secondary_terminal_render_height(300.0, false, true), 300.0);
        assert_eq!(secondary_terminal_render_height(300.0, true, false), 256.0);
        assert_eq!(secondary_terminal_render_height(300.0, true, true), 212.0);
        assert_eq!(secondary_terminal_render_height(50.0, true, true), 0.0);
        assert_eq!(
            secondary_terminal_render_height(f32::INFINITY, true, false),
            0.0
        );
    }

    #[test]
    fn inner_terminal_pty_and_ime_share_visible_split_bounds() {
        assert_eq!(
            primary_inner_terminal_render_size(1000.0, 600.0, false, true),
            (1000.0, 600.0)
        );
        assert_eq!(
            primary_inner_terminal_render_size(1000.0, 600.0, false, false),
            (1000.0, 600.0)
        );
        assert_eq!(
            primary_inner_terminal_render_size(1000.0, 600.0, true, true),
            (500.0, 600.0)
        );
        assert_eq!(
            primary_inner_terminal_render_size(1000.0, 600.0, true, false),
            (1000.0, 300.0)
        );
        assert_eq!(
            primary_inner_terminal_render_size(-20.0, 600.0, true, true),
            (0.0, 600.0)
        );
        assert_eq!(
            primary_inner_terminal_render_size(f32::NAN, 600.0, true, true),
            (0.0, 0.0)
        );
        assert_eq!(
            primary_inner_terminal_render_size(1000.0, f32::INFINITY, true, false),
            (0.0, 0.0)
        );
        // The same dimensions must bound the actual PTY cell count and IME
        // popup position, not just the floating-point layout calculation.
        for side_by_side in [true, false] {
            let (width, height) =
                primary_inner_terminal_render_size(1000.0, 600.0, true, side_by_side);
            let (cols, rows) = crate::terminal::estimate_terminal_viewport_with_line_height(
                width, height, 14.0, 1.3,
            )
            .expect("inner split should fit Terminal cells");
            let (ime_x, ime_y) = crate::terminal::terminal_ime_anchor_with_line_height(
                (100, 120),
                width,
                height,
                14.0,
                1.3,
            )
            .expect("inner split must fit IME cursor");
            assert!(ime_x <= width - 2.0 && ime_y <= height - 2.0);
            if side_by_side {
                assert!(cols < 70, "half-width Terminal must have fewer columns");
            } else {
                assert!(rows < 20, "half-height Terminal must have fewer rows");
            }
        }
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        assert!(source.contains("let (primary_terminal_width, primary_terminal_height) = primary_inner_terminal_render_size("));
        let anchor = source
            .split_once("let primary_ime_anchor =")
            .unwrap()
            .1
            .split_once("let secondary_ime_anchor =")
            .unwrap()
            .0;
        assert!(
            anchor.contains("primary_terminal_width,"),
            "primary IME must not use unsplit width"
        );
        assert!(
            anchor.contains("primary_terminal_height,"),
            "primary IME must not use unsplit height"
        );
        // PTY sizing must now observe the actual scroll viewport, not use
        // the shell-chrome estimate used as the first-frame IME fallback.
        assert!(source.contains("native_terminal_grid_ui::probe_with_top_inset(primary_fit_target.clone()"));
        assert!(source.contains("native_terminal_grid_ui::probe_with_top_inset(mixed_fit_target.clone()"));
        assert!(include_str!("native_workbench_terminal_render.rs").contains("native_terminal_grid_ui::probe(inner_fit_target.clone()"));
        let probe = include_str!("native_terminal_grid_ui.rs");
        let probe_source = probe.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(probe_source.contains("window.content_mask().bounds"));
        assert!(probe_source.contains("estimate_terminal_viewport_with_top_inset( width, height, cell_width, row_height, appearance, reserved_top,"));
        assert!(probe_source.contains("estimate_terminal_viewport_with_appearance( width, (height - reserved_top).max(0.0), cell_width, row_height, appearance,"));
    }

    #[test]
    fn terminal_panes_use_full_viewport_without_original_conversation_panel() {
        // Source fixtures must work for both LF and Windows CRLF checkouts.
        let source = crate::workbench_sources::WORKBENCH_SOURCE.replace("\r\n", "\n");
        assert!(!source.contains("native-original-conversation-"));
        assert!(!source.contains("inline_original"));
        assert!(source.contains("primary_width,\n            primary_height,"));
        assert!(source.contains(
            "let (primary_height, secondary_workbench_height) = mixed_pane_content_heights("
        ));
    }

    #[test]
    fn stacked_panes_subtract_their_own_chrome_after_equal_allocation() {
        // 800 - 52 top - 30 status - 2 seam = 716; each gets 358.
        assert_eq!(
            mixed_pane_content_heights(800.0, true, false, false, false),
            (314.0, 314.0)
        );
        assert_eq!(
            mixed_pane_content_heights(800.0, true, true, false, true),
            (241.0, 314.0)
        );
        assert_eq!(
            mixed_pane_content_heights(800.0, true, false, true, false),
            (314.0, 270.0)
        );
        assert_eq!(
            mixed_pane_content_heights(800.0, false, true, true, false),
            (628.0, 628.0)
        );
        assert_eq!(
            mixed_pane_content_heights(20.0, true, true, true, true),
            (0.0, 0.0)
        );
        assert_eq!(
            mixed_pane_content_heights(f32::NAN, true, false, false, false),
            (0.0, 0.0)
        );
    }

    #[test]
    fn reverse_pane_order_keeps_header_and_content_in_the_same_physical_pane() {
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let chrome = source
            .split_once("let primary_chrome =")
            .unwrap()
            .1
            .split_once("let (shared_chrome, stacked_primary_chrome)")
            .unwrap()
            .0;
        assert!(chrome.contains(r#".id("mixed-pane-aligned-headers")"#));
        assert!(chrome.contains("mixed_secondary_first, |header| header.flex_row_reverse()"));
        let body = source.split_once(r#".id("mixed-pane-layout")"#).unwrap().1;
        assert!(body.contains("pane.flex_row_reverse()"));
        assert!(body.contains("pane.flex_col_reverse()"));
        let primary = body
            .split_once(r#".id("mixed-primary-pane-wrapper")"#)
            .unwrap()
            .1
            .split_once(r#".id("mixed-secondary-pane")"#)
            .unwrap()
            .0;
        assert!(primary.contains(".children(stacked_primary_chrome)"));
        assert!(primary.contains(r#".id("mixed-primary-pane")"#));
    }

    #[test]
    fn inner_terminal_split_viewport_reserves_focus_header_in_both_orientations() {
        assert_eq!(TERMINAL_INNER_SPLIT_HEADER_HEIGHT, 28.0);
        assert_eq!(inner_secondary_terminal_render_height(500.0, true), 472.0);
        assert_eq!(inner_secondary_terminal_render_height(500.0, false), 222.0);
        assert_eq!(inner_secondary_terminal_render_height(12.0, true), 0.0);
        assert_eq!(inner_secondary_terminal_render_height(12.0, false), 0.0);
        assert_eq!(inner_secondary_terminal_render_height(f32::NAN, true), 0.0);
        assert_eq!(
            inner_secondary_terminal_render_height(f32::INFINITY, false),
            0.0
        );
        let source = crate::workbench_sources::WORKBENCH_SOURCE;
        let terminal_render = include_str!("native_workbench_terminal_render.rs");
        assert!(terminal_render.contains(".h(px(TERMINAL_INNER_SPLIT_HEADER_HEIGHT))"));
        let secondary = terminal_render.split_once(r#".id("terminal-secondary-focus")"#).unwrap().1;
        let viewport = secondary.split_once(r#".id("terminal-secondary-scroll")"#).unwrap().1;
        assert!(viewport.contains("native_terminal_grid_ui::probe(inner_fit_target.clone()"));
        assert!(!source.contains("let height = inner_secondary_terminal_render_height("));
    }

    #[test]
    fn hook_state_colors_match_classic_status_dots() {
        for (name, color) in [
            ("info", AGENT_WORKING),
            ("warning", AGENT_WAITING),
            ("error", AGENT_BLOCKED),
            ("success", AGENT_DONE),
        ] {
            assert!(
                FLUTTER.contains(&format!(
                    "static const Color {name} = Color(0xFF{color:06X});"
                )),
                "GPUI agent Hook color drift: {name}",
            );
        }
    }

    #[test]
    fn resource_manager_entry_and_panel_match_classic_structure() {
        let main = crate::workbench_sources::WORKBENCH_SOURCE;
        let bar = include_str!("native_status_bar.rs");
        let branch_pos = bar
            .find(".children(branch)")
            .expect("status branch popover");
        let resource_pos = bar
            .find(".child(self.resource_chip(window, cx))")
            .expect("resource manager chip");
        let keep_alive_pos = bar
            .find(".child(self.render_keep_alive_chip(cx))")
            .expect("keep alive chip");
        let runtime_pos = bar
            .find(".child(self.render_runtime_host_chip(cx))")
            .expect("runtime host chip");
        let management_pos = bar
            .find(".child(self.render_management_entry(cx))")
            .expect("management agent entry");
        assert!(
            branch_pos < resource_pos
                && resource_pos < keep_alive_pos
                && keep_alive_pos < runtime_pos
                && runtime_pos < management_pos,
            "status bar order must match Classic: branch, resources, keep alive, runtime, management agent"
        );
        assert!(!main.contains("native-runtime-status"));
        assert!(!main.contains("execution_plans_chip"));
        let quota = include_str!("native_agent_quota_ui.rs");
        assert!(quota.contains("UiIcon::Server"));
        assert!(quota.contains("\"Local\""));
        let branch = include_str!("native_git_graph_center_ui.rs");
        assert!(!branch.contains("NATIVE_APP_NAME"));
        let mgmt = include_str!("native_management_agent_ui.rs");
        assert!(!mgmt.contains("native-management-bots-dock"));
        let ui = include_str!("native_resource_ui.rs");
        let icons = include_str!("native_ui_icons.rs");
        assert!(icons.contains("CLASSIC_ACTIVITY_SVG"));
        assert!(icons.contains("CLASSIC_COFFEE_SVG"));
        assert!(ui.contains("UiIcon::Activity"));
        assert!(ui.contains("UiIcon::Terminal"));
        assert!(ui.contains(".border_l_1()"));
        assert!(ui.contains(".bg(rgb(ELEVATED))"));
        assert!(ui.contains("PathBuilder::stroke(px(1.0))"));
        assert!(!ui.contains("↳"));
        assert!(!ui.contains("—"));
    }
}
