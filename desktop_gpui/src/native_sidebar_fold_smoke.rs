//! Real painted Not Active and Archived groups with a synthetic catalog.
//! Refreshes are parked, so the fixture never reaches a user's Runtime Host.
use super::*;
use alera_gpui_desktop::project_tree::ProjectTreeGroup;
use alera_gpui_desktop::runtime_catalog::{RuntimeCatalog, RuntimeProject, RuntimeWorkspace};
use std::cell::RefCell;

thread_local! {
    static HEADERS: RefCell<HashMap<SidebarFold, (gpui::Bounds<gpui::Pixels>, usize, bool)>> = RefCell::new(HashMap::new());
}

pub(super) fn probe(header: SidebarFoldHeader) -> gpui::AnyElement {
    gpui::canvas(|bounds, _, _| bounds, move |bounds, _, _, _| {
        HEADERS.with(|headers| headers.borrow_mut().insert(header.fold, (bounds, header.count, header.expanded)));
    }).absolute().top_0().left_0().size_full().into_any_element()
}

fn drawn(entity: &Entity<Workbench>, window: &mut Window, cx: &mut App) -> HashMap<SidebarFold, (gpui::Bounds<gpui::Pixels>, usize, bool)> {
    HEADERS.with(|headers| headers.borrow_mut().clear());
    entity.update(cx, |_, cx| cx.notify());
    window.draw(cx).clear(cx);
    HEADERS.with(|headers| headers.borrow().clone())
}

fn click(position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position, ..Default::default() }), cx);
    window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left, position, click_count: 1, ..Default::default()
    }), cx);
    window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left, position, click_count: 1, ..Default::default()
    }), cx);
}

fn session(workspace: &str) -> alera_gpui_desktop::terminal::TerminalSession {
    alera_gpui_desktop::terminal::TerminalSession {
        handle: format!("{workspace}-handle"), workspace_id: workspace.into(), tab_id: format!("{workspace}-tab"),
        running: true, agent_type: Some("codex".into()), agent_state: None, interrupted: false,
        agent_state_started_at: None, agent_updated_at: None, agent_context: None,
        builtin_mcp_status: None, shell_family: None, awaits_confirmation: false, display_agent_type: None,
    }
}

fn install(view: &mut Workbench) {
    let root = view.model.root().to_path_buf();
    let names = ["main", "running", "idle-one", "idle-two", "pinned", "archived"];
    let path = |name: &str| if name == "main" { root.clone() } else { root.join("fixture-worktrees").join(name) };
    let other = root.join("fixture-other");
    view.project_tree_loading = true;
    view.saved_projects.clear();
    view.collapsed_project_roots.clear();
    view.project_tree_groups = vec![ProjectTreeGroup {
        root: root.clone(), label: "Sample".into(), is_saved: false, is_active: true,
        worktrees: names.iter().map(|name| WorktreeEntry {
            path: path(name), branch: Some((*name).into()), detached: false, locked: false, prunable: false,
            is_primary: *name == "main",
        }).collect(),
        error: None,
    }, ProjectTreeGroup {
        // Its quiet main checkout never folds, so it must not add a header.
        root: other.clone(), label: "Other".into(), is_saved: false, is_active: false,
        worktrees: vec![WorktreeEntry {
            path: other.clone(), branch: Some("main".into()), detached: false, locked: false, prunable: false,
            is_primary: true,
        }],
        error: None,
    }];
    let mut catalog = RuntimeCatalog::default();
    catalog.projects.push(RuntimeProject { id: "sample".into(), name: "Sample".into(), root: root.clone() });
    catalog.workspaces = names.iter().map(|name| RuntimeWorkspace {
        id: (*name).into(), project_id: "sample".into(), name: (*name).into(), path: path(name),
        branch: Some((*name).into()), is_pinned: *name == "pinned", tag_names: vec![], tag_ids: vec![],
        section_id: None, parent_workspace_id: None, is_archived: *name == "archived",
    }).collect();
    catalog.projects.push(RuntimeProject { id: "other".into(), name: "Other".into(), root: other.clone() });
    catalog.workspaces.push(RuntimeWorkspace {
        id: "other-main".into(), project_id: "other".into(), name: "main".into(), path: other,
        branch: Some("main".into()), is_pinned: false, tag_names: vec![], tag_ids: vec![],
        section_id: None, parent_workspace_id: None, is_archived: false,
    });
    view.runtime_catalog = Some(Arc::new(catalog));
    view.terminals.update_sessions(vec![session("running")]);
}

pub(crate) const STEPS: usize = 4;

pub(crate) fn advance(step: usize, entity: &Entity<Workbench>, window: &mut Window, cx: &mut App) -> Result<bool, String> {
    entity.update(cx, |view, _| install(view));
    let headers = drawn(entity, window, cx);
    let (Some(idle), Some(archived)) = (headers.get(&SidebarFold::NotActive), headers.get(&SidebarFold::Archived)) else {
        return Ok(false);
    };
    if (idle.1, archived.1) != (2, 1) {
        return Err(format!("wrong group counts: {} idle, {} archived", idle.1, archived.1));
    }
    let gap = f32::from(archived.0.top() - idle.0.top());
    match step {
        0 => {
            if idle.2 || archived.2 || (gap - 28.0).abs() > 1.0 {
                return Err(format!("groups did not start folded: gap {gap}"));
            }
            click(idle.0.center(), window, cx);
        }
        1 => {
            if !idle.2 || archived.2 || (gap - 84.0).abs() > 1.0 {
                return Err(format!("click did not open Not Active: open {}, gap {gap}", idle.2));
            }
            if std::env::var_os("ALERA_GPUI_GRAPH_SMOKE_CAPTURE_WAIT").is_some() {
                return Ok(false);
            }
            click(idle.0.center(), window, cx);
        }
        2 => {
            if idle.2 {
                return Err("second click did not fold Not Active".into());
            }
            entity.update(cx, |view, cx| view.sidebar_search_input.update(cx, |input, cx| input.set_query("idle", cx)));
            let found = drawn(entity, window, cx);
            if !found.get(&SidebarFold::NotActive).is_some_and(|header| header.2) {
                return Err("search did not reveal Not Active matches".into());
            }
            entity.update(cx, |view, cx| view.sidebar_search_input.update(cx, |input, cx| input.set_query("", cx)));
        }
        3 => {
            if idle.2 || !entity.read(cx).expanded_sidebar_folds.is_empty() {
                return Err("search changed the folded state".into());
            }
            println!("PASS Not Active and Archived groups fold, open, count and follow search");
        }
        _ => {}
    }
    Ok(true)
}
