//! Compact, tooltip-backed toolbar controls for the experimental GPUI UI.
//!
//! Mirror Classic's semantic split: Lucide for ordinary UI controls and
//! VS Code Codicons for source-control actions and file-type fallbacks.
//! Keep this mapping centralized instead of inventing glyphs per toolbar.
use crate::native_file_icons::material_icon_svg;
use alera_gpui_desktop::visual_tokens::{MUTED, TAB_CLOSE_ICON_SIZE, TAB_CLOSE_TARGET_SIZE, TEXT};
use gpui::{div, px, rgb, Div, ElementId, ParentElement, SharedString, Styled};
use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Checks,
    Secure,
    Download,
    Warning,
    Success,
    Error,
    Blocked,
    Loading,
    Composer,
    Layers,
    Bell,
    CalendarClock,
    PanelTop,
    PanelBottom,
    Add,
    Activity,
    Coffee,
    /// Classic Settings categories use semantic Lucide pictograms.
    User,
    Sliders,
    Bot,
    Gauge,
    Sparkles,
    Mic,
    Text,
    Code,
    Keyboard,
    Smartphone,
    Server,
    NewFile,
    NewFolder,
    Folder,
    FolderOpen,
    Files,
    File,
    FileCode,
    FileMedia,
    FilePdf,
    FileZip,
    FileBinary,
    Open,
    Maximize,
    ChevronUp,
    ArrowUp,
    ArrowRight,
    Reply,
    ArrowDown,
    Copy,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Refresh,
    CollapseAll,
    ExpandAll,
    Visible,
    Hidden,
    Search,
    List,
    GridView,
    Outline,
    GripVertical,
    PullRequest,
    Edit,
    Delete,
    More,
    Settings,
    PanelLeft,
    PanelRight,
    ChevronsRight,
    ChevronsLeft,
    Close,
    Pin,
    /// Classic quota rows use Lucide `pin-off` when a provider is hidden
    /// from the status bar. GPUI Kit 0.9 has no `PinOff` asset.
    PinOff,
    Terminal,
    Graph,
    GitCompare,
    Branch,
    GitStage,
    GitUnstage,
    GitDiscard,
    GitRefresh,
    GitCommit,
    GitFetch,
    GitPull,
    GitPush,
    GitMerge,
    History,
    Save,
    SaveAs,
    Check,
    Attach,
    Quote,
    Tasks,
    TaskOpen,
    TaskCurrent,
    Fork,
    Cut,
    Paste,
    Link,
    External,
    Publish,
    Stash,
    StashPop,
    Tag,
    Archive,
    Inactive,
    Stop,
    Reset,
    Worktree,
    Star,
    Tool,
    Globe,
    Shield,
    ShieldQuestion,
    ScrollTop,
    Thought,
}

impl UiIcon {
    pub const fn glyph(self) -> char {
        match self {
            Self::User
            | Self::Activity
            | Self::Coffee
            | Self::Sliders
            | Self::Bot
            | Self::Gauge
            | Self::Sparkles
            | Self::Mic
            | Self::Text
            | Self::Code
            | Self::Keyboard
            | Self::Smartphone
            | Self::Server
            | Self::Attach
            | Self::Quote
            | Self::Tasks
            | Self::TaskOpen
            | Self::TaskCurrent
            | Self::Fork
            | Self::Tool
            | Self::Globe
            | Self::Shield
            | Self::ShieldQuestion
            | Self::ScrollTop
            | Self::Thought => '\u{eb52}',
            Self::Add | Self::GitStage => '\u{ea60}',
            Self::NewFile => '\u{ea7f}',
            Self::NewFolder => '\u{ea80}',
            Self::Folder => '\u{ea83}',
            Self::FolderOpen => '\u{eaf7}',
            Self::File | Self::Files => '\u{ec5e}',
            Self::FileCode => '\u{eae9}',
            Self::FileMedia => '\u{eaea}',
            Self::FilePdf => '\u{eaeb}',
            Self::FileZip => '\u{eaef}',
            Self::FileBinary => '\u{eae8}',
            Self::Open | Self::Maximize => '\u{eaf7}',
            Self::ChevronUp => '\u{eab7}',
            Self::ArrowUp => '\u{eaa1}',
            Self::ArrowRight => '\u{ea9c}',
            Self::Reply => '\u{ea7d}',
            Self::ArrowDown => '\u{ea9a}',
            Self::Copy => '\u{ebcc}',
            Self::ChevronDown => '\u{eab4}',
            Self::ChevronLeft => '\u{eab5}',
            Self::ChevronRight => '\u{eab6}',
            Self::Refresh => '\u{eb37}',
            Self::CollapseAll | Self::ExpandAll => '\u{eac5}',
            Self::Visible | Self::Hidden => '\u{eb62}',
            Self::Search => '\u{ea6d}',
            Self::List | Self::GridView | Self::Outline => '\u{eb60}',
            Self::GripVertical => '\u{eb60}',
            Self::PullRequest => '\u{ea64}',
            Self::Edit => '\u{ea73}',
            Self::Delete => '\u{ea81}',
            Self::More => '\u{ea7c}',
            Self::Settings => '\u{eb52}',
            Self::PanelLeft | Self::PanelRight | Self::ChevronsRight => '\u{eab6}',
            Self::ChevronsLeft => '\u{eab5}',
            Self::Close => '\u{ea76}',
            Self::Pin | Self::PinOff => '\u{eb2b}',
            Self::Terminal => '\u{ea85}',
            Self::Graph | Self::GitCompare => '\u{eb03}',
            Self::Branch => '\u{ec8e}',
            Self::GitUnstage => '\u{eb3b}',
            Self::GitDiscard => '\u{eae2}',
            Self::GitRefresh => '\u{eb37}',
            Self::GitCommit | Self::Check => '\u{eab2}',
            Self::GitFetch => '\u{ecb2}',
            Self::GitPull => '\u{eb40}',
            Self::GitPush => '\u{eb41}',
            Self::GitMerge => '\u{eafe}',
            Self::History => '\u{ea82}',
            Self::Save => '\u{eb4b}',
            Self::SaveAs => '\u{eb4a}',
            // Drawn from the bundled Lucide files below.
            Self::Cut | Self::Paste | Self::Link | Self::External | Self::Publish
            | Self::Stash | Self::StashPop | Self::Tag | Self::Archive | Self::Inactive | Self::Stop | Self::Reset
            | Self::Worktree | Self::Star | Self::Checks | Self::Secure | Self::Download
            | Self::Warning | Self::Success | Self::Error | Self::Blocked | Self::Loading
            | Self::Composer | Self::Layers | Self::Bell | Self::CalendarClock | Self::PanelTop | Self::PanelBottom => '\u{eab2}',
        }
    }
}

/// Lightweight approximation of Flutter Classic's Material Icon Theme:
/// one distinct file-type glyph, rather than the Native placeholder dot.
pub fn explorer_file_icon(name: &str, is_directory: bool, expanded: bool) -> UiIcon {
    if is_directory {
        return if expanded {
            UiIcon::FolderOpen
        } else {
            UiIcon::Folder
        };
    }
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" | "dart" | "js" | "jsx" | "ts" | "tsx" | "py" | "go" | "java" | "cpp" | "c" | "h"
        | "cs" | "php" | "swift" | "kt" | "json" | "yaml" | "yml" | "xml" | "toml" | "html"
        | "css" | "sh" | "ps1" | "sql" => UiIcon::FileCode,
        "png" | "jpg" | "jpeg" | "webp" | "svg" | "gif" | "ico" | "bmp" | "mp4" | "mp3"
        | "webm" | "mov" | "wav" => UiIcon::FileMedia,
        "pdf" => UiIcon::FilePdf,
        "zip" | "7z" | "rar" | "tar" | "gz" | "epub" => UiIcon::FileZip,
        "exe" | "dll" | "so" | "bin" | "wasm" | "db" => UiIcon::FileBinary,
        _ => UiIcon::File,
    }
}

/// Classic's ordinary buttons use Lucide while Git actions use Codicons.
fn lucide_name(kind: UiIcon) -> Option<LucideIcon> {
    Some(match kind {
        UiIcon::User => LucideIcon::User,
        UiIcon::Sliders => LucideIcon::SlidersHorizontal,
        UiIcon::Bot => LucideIcon::Bot,
        UiIcon::Gauge => LucideIcon::Gauge,
        UiIcon::Sparkles => LucideIcon::Sparkles,
        UiIcon::Mic => LucideIcon::Mic,
        UiIcon::Text => LucideIcon::FileText,
        UiIcon::Code => LucideIcon::Code,
        UiIcon::Keyboard => LucideIcon::Keyboard,
        UiIcon::Smartphone => LucideIcon::Smartphone,
        UiIcon::Server => LucideIcon::Server,
        UiIcon::Add => LucideIcon::Plus,
        UiIcon::Activity | UiIcon::Coffee => return None, // Classic Lucide SVGs below.
        UiIcon::NewFile => LucideIcon::FilePlus,
        UiIcon::NewFolder => LucideIcon::FolderPlus,
        UiIcon::Folder => LucideIcon::Folder,
        UiIcon::FolderOpen | UiIcon::Open => LucideIcon::FolderOpen,
        UiIcon::Maximize => return None, // Classic's Lucide maximize SVG below.
        UiIcon::Files => LucideIcon::Files,
        UiIcon::File => LucideIcon::FileText,
        UiIcon::ChevronUp => LucideIcon::ChevronUp,
        UiIcon::ArrowUp => LucideIcon::ArrowUp,
        UiIcon::ArrowRight => LucideIcon::ArrowRight,
        UiIcon::Reply => LucideIcon::Reply,
        UiIcon::ArrowDown => LucideIcon::ArrowDown,
        UiIcon::Copy => LucideIcon::Copy,
        UiIcon::ChevronDown => LucideIcon::ChevronDown,
        UiIcon::ChevronLeft => LucideIcon::ChevronLeft,
        UiIcon::ChevronRight => LucideIcon::ChevronRight,
        UiIcon::Refresh => LucideIcon::RefreshCw,
        UiIcon::CollapseAll => LucideIcon::ChevronsDownUp,
        UiIcon::ExpandAll => LucideIcon::ChevronsUpDown,
        UiIcon::Visible => LucideIcon::Eye,
        UiIcon::Hidden => LucideIcon::EyeOff,
        UiIcon::Search => LucideIcon::Search,
        UiIcon::List => LucideIcon::List,
        UiIcon::GridView => LucideIcon::LayoutGrid,
        UiIcon::Outline => LucideIcon::TableOfContents,
        UiIcon::GripVertical => LucideIcon::GripVertical,
        UiIcon::PullRequest => LucideIcon::GitPullRequest,
        UiIcon::Edit => LucideIcon::Pencil,
        UiIcon::Delete => LucideIcon::Trash, // GPUI Kit 0.9's Trash SVG is Classic's trash2 shape.
        UiIcon::More => LucideIcon::Ellipsis,
        UiIcon::Settings => LucideIcon::Settings,
        UiIcon::PanelLeft => LucideIcon::PanelLeft,
        UiIcon::PanelRight => LucideIcon::PanelRight,
        UiIcon::ChevronsRight => LucideIcon::ChevronsRight,
        UiIcon::ChevronsLeft => LucideIcon::ChevronsLeft,
        UiIcon::Close => LucideIcon::X,
        UiIcon::Pin => LucideIcon::Pin,
        UiIcon::PinOff => return None,
        UiIcon::Terminal => LucideIcon::Terminal,
        UiIcon::Graph => LucideIcon::GitGraph,
        UiIcon::GitCompare => LucideIcon::GitCompare,
        UiIcon::Branch => LucideIcon::GitBranch,
        UiIcon::GitMerge => LucideIcon::GitMerge,
        UiIcon::History => return None, // Draw the missing Classic history SVG below.
        UiIcon::Save => LucideIcon::Save,
        UiIcon::Check => LucideIcon::Check,
        UiIcon::Tool => LucideIcon::Wrench,
        UiIcon::Globe => LucideIcon::Globe,
        UiIcon::Shield => LucideIcon::Shield,
        UiIcon::ShieldQuestion => LucideIcon::ShieldQuestionMark,
        UiIcon::ScrollTop => LucideIcon::ArrowUpToLine,
        UiIcon::Thought => LucideIcon::Brain,
        // Keep Classic Codicons for source control, and the differentiated
        // Codicon file-type glyphs until Material SVG icons are integrated.
        UiIcon::FileCode
        | UiIcon::FileMedia
        | UiIcon::FilePdf
        | UiIcon::FileZip
        | UiIcon::FileBinary
        | UiIcon::GitStage
        | UiIcon::GitUnstage
        | UiIcon::GitDiscard
        | UiIcon::GitRefresh
        | UiIcon::GitCommit
        | UiIcon::GitFetch
        | UiIcon::GitPull
        | UiIcon::GitPush
        | UiIcon::SaveAs
        | UiIcon::Attach
        | UiIcon::Quote
        | UiIcon::Tasks
        | UiIcon::TaskOpen
        | UiIcon::TaskCurrent
        | UiIcon::Fork
        | UiIcon::Cut
        | UiIcon::Paste
        | UiIcon::Link
        | UiIcon::External
        | UiIcon::Publish
        | UiIcon::Stash
        | UiIcon::StashPop
        | UiIcon::Tag
        | UiIcon::Archive
        | UiIcon::Inactive
        | UiIcon::Stop
        | UiIcon::Reset
        | UiIcon::Worktree
        | UiIcon::Star
        | UiIcon::Checks
        | UiIcon::Secure
        | UiIcon::Download
        | UiIcon::Warning
        | UiIcon::Success
        | UiIcon::Error
        | UiIcon::Blocked
        | UiIcon::Loading | UiIcon::Composer | UiIcon::Layers | UiIcon::Bell | UiIcon::CalendarClock | UiIcon::PanelTop | UiIcon::PanelBottom => return None,
    })
}

/// Classic uses Lucide `history`, which GPUI Kit 0.9 does not expose.
/// Use the original Lucide stroke paths instead of its unrelated clock icon.
/// Lucide artwork is ISC-licensed, matching the existing Lucide asset family.
const CLASSIC_HISTORY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/>
<path d="M3 3v5h5"/>
<path d="M12 7v5l4 2"/>
</svg>"#;

/// Lucide `pin-off` (ISC), the same glyph Classic uses for an unpinned quota.
const CLASSIC_PIN_OFF_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M12 17v5"/>
<path d="M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89"/>
<path d="m2 2 20 20"/>
<path d="M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11"/>
</svg>"#;

// Same Lucide maximize icon as Classic's Open Commit Graph button.
const CLASSIC_MAXIMIZE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M8 3H5a2 2 0 0 0-2 2v3"/>
<path d="M21 8V5a2 2 0 0 0-2-2h-3"/>
<path d="M3 16v3a2 2 0 0 0 2 2h3"/>
<path d="M16 21h3a2 2 0 0 0 2-2v-3"/>
</svg>"#;

/// Lucide icons (ISC) that GPUI Kit does not name.
const PAPERCLIP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551"/>
</svg>"#;
const QUOTE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M17 5H3"/>
<path d="M21 12H8"/>
<path d="M21 19H8"/>
<path d="M3 12v7"/>
</svg>"#;
const TASKS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M13 5h8"/>
<path d="M13 12h8"/>
<path d="M13 19h8"/>
<path d="m3 17 2 2 4-4"/>
<path d="m3 7 2 2 4-4"/>
</svg>"#;
const TASK_OPEN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<circle cx="12" cy="12" r="10"/>
</svg>"#;
const TASK_CURRENT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<circle cx="12" cy="12" r="2"/>
<circle cx="12" cy="12" r="10"/>
</svg>"#;
const FORK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<circle cx="12" cy="18" r="3"/>
<circle cx="6" cy="6" r="3"/>
<circle cx="18" cy="6" r="3"/>
<path d="M18 9v2c0 .6-.4 1-1 1H7c-.6 0-1-.4-1-1V9"/>
<path d="M12 12v3"/>
</svg>"#;

// Lucide `activity` (ISC), matching Classic's AleraIcons.resources.
const CLASSIC_ACTIVITY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/>
</svg>"#;

// Lucide `coffee` (ISC), matching Classic's AleraIcons.keepAlive.
const CLASSIC_COFFEE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<path d="M10 2v2"/>
<path d="M14 2v2"/>
<path d="M16 8a1 1 0 0 1 1 1v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1h14a4 4 0 1 1 0 8h-1"/>
<path d="M6 2v2"/>
</svg>"#;

pub fn icon(icon: UiIcon, size_px: f32, color: u32) -> Div {
    let frame = div()
        .w(px(size_px))
        .h(px(size_px))
        .flex()
        .items_center()
        .justify_center();
    if icon == UiIcon::Maximize {
        return frame.child(
            Icon::default()
                .data(CLASSIC_MAXIMIZE_SVG)
                .with_size(px(size_px))
                .text_color(rgb(color)),
        );
    }
    if let Some(svg) = match icon {
        UiIcon::Activity => Some(CLASSIC_ACTIVITY_SVG),
        UiIcon::Coffee => Some(CLASSIC_COFFEE_SVG),
        UiIcon::History => Some(CLASSIC_HISTORY_SVG),
        UiIcon::PinOff => Some(CLASSIC_PIN_OFF_SVG),
        UiIcon::Attach => Some(PAPERCLIP_SVG),
        UiIcon::Quote => Some(QUOTE_SVG),
        UiIcon::Tasks => Some(TASKS_SVG),
        UiIcon::TaskOpen => Some(TASK_OPEN_SVG),
        UiIcon::TaskCurrent => Some(TASK_CURRENT_SVG),
        UiIcon::Fork => Some(FORK_SVG),
        _ => lucide_file(icon),
    } {
        return frame.child(
            Icon::default()
                .data(svg)
                .with_size(px(size_px))
                .text_color(rgb(color)),
        );
    }
    if let Some(name) = lucide_name(icon) {
        frame.child(
            Icon::new(name)
                .with_size(px(size_px))
                .text_color(rgb(color)),
        )
    } else {
        frame
            .font_family("codicon")
            .text_size(px(size_px))
            .text_color(rgb(color))
            .child(icon.glyph().to_string())
    }
}

/// One of eight positions of a spinner. The caller decides when it moves, so
/// it never asks for a frame of its own.
pub fn stepped_spinner(size_px: f32, step: u64, color: u32) -> Div {
    let turn = (step % 8) as f32 / 8.;
    div().size(px(size_px)).flex_shrink_0().child(
        Icon::new(LucideIcon::LoaderCircle)
            .with_size(px(size_px))
            .text_color(rgb(color))
            .rotate(gpui::radians(turn * std::f32::consts::TAU)),
    )
}

/// Lucide (ISC) artwork that GPUI Kit does not expose by name.
fn lucide_file(kind: UiIcon) -> Option<&'static [u8]> {
    macro_rules! lucide {
        ($name:literal) => {
            include_bytes!(concat!("../assets/lucide/", $name, ".svg")).as_slice()
        };
    }
    Some(match kind {
        UiIcon::Copy => lucide!("copy"),
        UiIcon::Cut => lucide!("scissors"),
        UiIcon::Paste => lucide!("clipboard-paste"),
        UiIcon::Link => lucide!("link"),
        UiIcon::External => lucide!("external-link"),
        UiIcon::Publish => lucide!("cloud-upload"),
        UiIcon::Stash | UiIcon::Archive => lucide!("archive"),
        UiIcon::StashPop => lucide!("archive-restore"),
        UiIcon::Tag => lucide!("tag"),
        UiIcon::Stop => lucide!("circle-stop"),
        UiIcon::Inactive => lucide!("circle-dashed"),
        UiIcon::Reset => lucide!("rotate-ccw"),
        UiIcon::Worktree => lucide!("folder-git-2"),
        UiIcon::Star => lucide!("star"),
        UiIcon::Checks => lucide!("list-checks"),
        UiIcon::Secure => lucide!("shield-check"),
        UiIcon::Download => lucide!("download"),
        UiIcon::Warning => lucide!("triangle-alert"),
        UiIcon::Success => lucide!("circle-check"),
        UiIcon::Error => lucide!("circle-alert"),
        UiIcon::Blocked => lucide!("ban"),
        UiIcon::Loading => lucide!("loader-circle"),
        UiIcon::Composer => lucide!("message-square-plus"),
        UiIcon::Layers => lucide!("layers"),
        UiIcon::Bell => lucide!("bell"),
        UiIcon::CalendarClock => lucide!("calendar-clock"),
        UiIcon::PanelTop => lucide!("panel-top"),
        UiIcon::PanelBottom => lucide!("panel-bottom"),
        _ => return None,
    })
}

/// A popup menu draws its own leading icon and accepts only SVG artwork, so
/// the Codicon Git actions use their nearest Lucide shape there.
pub fn menu_icon(kind: UiIcon) -> Icon {
    macro_rules! lucide {
        ($name:literal) => {
            Icon::default()
                .data(include_bytes!(concat!("../assets/lucide/", $name, ".svg")).as_slice())
        };
    }
    match kind {
        UiIcon::GitStage => lucide!("plus"),
        UiIcon::GitUnstage => lucide!("minus"),
        UiIcon::GitDiscard => lucide!("undo-2"),
        UiIcon::GitCommit => lucide!("check"),
        UiIcon::GitFetch => lucide!("cloud-download"),
        UiIcon::GitPull => lucide!("arrow-down-to-line"),
        UiIcon::GitPush => lucide!("arrow-up-from-line"),
        UiIcon::GitRefresh => lucide!("refresh-cw"),
        UiIcon::History => Icon::default().data(CLASSIC_HISTORY_SVG),
        _ => match (lucide_file(kind), lucide_name(kind)) {
            (Some(svg), _) => Icon::default().data(svg),
            (None, Some(name)) => Icon::new(name),
            (None, None) => lucide!("file"),
        },
    }
}

/// Icon for a menu that Windows draws. It is not tinted there, so
/// `currentColor` would be black on the dark menu.
pub fn native_menu_icon(kind: UiIcon, cx: &gpui::App) -> Icon {
    let svg = lucide_file(kind).map(std::borrow::Cow::Borrowed).or_else(|| {
        let path = lucide_name(kind)?.path();
        cx.asset_source().load(&path).ok().flatten()
    });
    match svg.as_deref().and_then(|svg| std::str::from_utf8(svg).ok()) {
        Some(svg) => Icon::default().data(svg.replace("currentColor", &format!("#{TEXT:06x}")).as_bytes()),
        None => menu_icon(kind),
    }
}

/// Show Classic's bundled multicolor Material Icon Theme when available;
/// unknown files keep the old Lucide/Codicon fallback with no runtime IO.
pub fn explorer_file_icon_element(
    name: &str,
    is_directory: bool,
    expanded: bool,
    size_px: f32,
    fallback_color: u32,
) -> Div {
    let frame = div()
        .w(px(size_px))
        .h(px(size_px))
        .flex()
        .items_center()
        .justify_center();
    if let Some(svg) = material_icon_svg(name, is_directory, expanded) {
        frame.child(Icon::default().data(svg).with_size(px(size_px)))
    } else {
        frame.child(icon(
            explorer_file_icon(name, is_directory, expanded),
            size_px,
            fallback_color,
        ))
    }
}

/// Classic's Tab X is a 12px glyph in a compact target, unlike the
/// standard 30px toolbar controls. Preserve that hierarchy in both panes.
pub fn tab_close_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id)
        .tooltip(label)
        .compact()
        .w(px(TAB_CLOSE_TARGET_SIZE))
        .h(px(TAB_CLOSE_TARGET_SIZE))
        .p_0()
        .child(icon(UiIcon::Close, TAB_CLOSE_ICON_SIZE, MUTED))
        .ghost()
}

/// GPUI Kit owns the button, hover, focus, and tooltip semantics. Keep
/// Alera's Codicon glyph mapping for Classic-compatible Git/file icons.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_kind: UiIcon,
    label: impl Into<SharedString>,
    active: bool,
) -> Button {
    let button = Button::new(id)
        .tooltip(label)
        .compact()
        .w(px(30.0))
        .h(px(30.0))
        .p_0()
        .child(icon(icon_kind, 16.0, if active { TEXT } else { MUTED }));
    if active {
        button.secondary()
    } else {
        button.ghost()
    }
}

/// Compact Classic toolbar action for the default 315px sidebar.
pub fn sidebar_icon_button(
    id: impl Into<ElementId>,
    icon_kind: UiIcon,
    label: impl Into<SharedString>,
    active: bool,
) -> Button {
    let button = Button::new(id)
        .tooltip(label)
        .compact()
        .w(px(26.0))
        .h(px(26.0))
        .p_0()
        .child(icon(icon_kind, 15.0, if active { TEXT } else { MUTED }));
    if active {
        button.secondary()
    } else {
        button.ghost()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSIC_CODICONS: &str =
        include_str!("../../lib/src/design_system/icons/alera_codicons.dart");
    const CLASSIC_BUTTON: &str =
        include_str!("../../lib/src/design_system/buttons/alera_icon_button.dart");
    const CLASSIC_ICONS: &str = include_str!("../../lib/src/design_system/icons/alera_icons.dart");

    #[test]
    fn git_action_codicons_match_classic_semantic_registry() {
        for (name, icon) in [
            ("add", UiIcon::GitStage),
            ("remove", UiIcon::GitUnstage),
            ("discard", UiIcon::GitDiscard),
            ("check", UiIcon::GitCommit),
            ("gitFetch", UiIcon::GitFetch),
            ("repoPull", UiIcon::GitPull),
            ("repoPush", UiIcon::GitPush),
        ] {
            let expected = format!(
                "static const IconData {name} = IconData(0x{:x}, fontFamily: _family);",
                icon.glyph() as u32,
            );
            assert!(
                CLASSIC_CODICONS.contains(&expected),
                "Classic icon drift: {name}"
            );
        }
    }

    #[test]
    fn common_action_icons_match_classic_lucide_registry() {
        for (classic_name, classic_variant, native) in [
            ("add", "plus", UiIcon::Add),
            ("newFile", "filePlus", UiIcon::NewFile),
            ("newFolder", "folderPlus", UiIcon::NewFolder),
            ("copyFiles", "files", UiIcon::Files),
            ("refresh", "refreshCw", UiIcon::Refresh),
            ("search", "search", UiIcon::Search),
            ("delete", "trash2", UiIcon::Delete),
            ("gitBranch", "gitBranch", UiIcon::Branch),
            ("gitGraph", "gitGraph", UiIcon::Graph),
            ("diff", "gitCompare", UiIcon::GitCompare),
            ("gridView", "layoutGrid", UiIcon::GridView),
            ("outline", "tableOfContents", UiIcon::Outline),
            ("expandAll", "chevronsUpDown", UiIcon::ExpandAll),
            ("collapseAll", "chevronsDownUp", UiIcon::CollapseAll),
        ] {
            assert!(
                CLASSIC_ICONS.contains(&format!(
                    "static const IconData {classic_name} = LucideIcons.{classic_variant};"
                )),
                "Classic Lucide mapping drift: {classic_name}",
            );
            assert!(
                lucide_name(native).is_some(),
                "Missing Lucide: {classic_name}"
            );
        }
        assert_eq!(lucide_name(UiIcon::GitStage), None);
        assert_eq!(lucide_name(UiIcon::GitDiscard), None);
    }

    #[test]
    fn quota_pin_icons_match_classic_pin_and_pin_off() {
        assert!(CLASSIC_ICONS.contains("static const IconData pin = LucideIcons.pin;"));
        assert!(CLASSIC_ICONS.contains("static const IconData pinOff = LucideIcons.pinOff;"));
        assert_eq!(lucide_name(UiIcon::Pin), Some(LucideIcon::Pin));
        assert_eq!(lucide_name(UiIcon::PinOff), None);
        let svg = std::str::from_utf8(CLASSIC_PIN_OFF_SVG).unwrap();
        assert!(svg.contains("m2 2 20 20"));
    }

    #[test]
    fn toolbar_button_size_matches_classic() {
        assert!(CLASSIC_BUTTON.contains("defaultIconSize = 16;"));
        assert!(CLASSIC_BUTTON.contains("defaultMinSize = 30;"));
    }
}
