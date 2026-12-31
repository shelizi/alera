use alera_gpui_desktop::native_i18n::{tr, tr_message};
use gpui::{div, prelude::*, px, rgb, App, IntoElement, UniformListScrollHandle, Window};
use gpui_kit::component::{list::ListItem, button::{Button, ButtonVariants as _}, Disableable as _, Selectable as _, Sizable as _};
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, rc::Rc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BranchPickerRow {
    pub name: String,
    pub remote: bool,
    pub label: String,
}

impl BranchPickerRow {
    pub fn reference(&self) -> String {
        if self.remote { format!("refs/remotes/{}", self.name) } else { self.name.clone() }
    }

    pub fn full_reference(&self) -> String {
        if self.remote { format!("refs/remotes/{}", self.name) } else { format!("refs/heads/{}", self.name) }
    }

    pub fn identity(&self) -> String {
        format!("branch-choice:{}:{}", if self.remote { "remote" } else { "local" }, self.name)
    }
}

/// One search viewport per dialog. Late exit-animation renders/callbacks
/// cannot revive an old selection, and only an actual filter change resets it.
pub(super) struct BranchPickerViewport {
    scroll: UniformListScrollHandle,
    last_query: RefCell<Option<String>>,
    active: Cell<bool>,
    collapsed_folders: RefCell<HashSet<String>>,
    inventory: RefCell<Vec<FavoriteBranchRow>>,
    inventory_initialized: Cell<bool>,
    available_count: Cell<usize>,
    entry_cache: RefCell<Option<Rc<Vec<BranchPickerEntry>>>>,
    #[cfg(feature = "kit-interaction-smoke")]
    rendered: Rc<RefCell<Vec<usize>>>,
}

impl BranchPickerViewport {
    pub fn new() -> Self {
        Self {
            scroll: UniformListScrollHandle::new(),
            last_query: RefCell::new(None),
            active: Cell::new(true),
            collapsed_folders: RefCell::new(HashSet::new()),
            inventory: RefCell::new(Vec::new()),
            inventory_initialized: Cell::new(false),
            available_count: Cell::new(0),
            entry_cache: RefCell::new(None),
            #[cfg(feature = "kit-interaction-smoke")]
            rendered: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn sync_query(&self, query: &str) {
        let normalized = query.trim().to_lowercase();
        let mut last = self.last_query.borrow_mut();
        if last.as_ref() != Some(&normalized) {
            self.scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
            *last = Some(normalized);
            *self.entry_cache.borrow_mut() = None;
        }
    }

    /// Applies a new inventory by complete Git ref, preserving equal rows and
    /// the existing viewport when the Host returns an unchanged snapshot.
    pub fn update_inventory(&self, rows: Vec<FavoriteBranchRow>, available_count: usize) -> bool {
        let unchanged = {
            let current = self.inventory.borrow();
            let current_by_reference = current.iter().map(|row| (row.branch.full_reference(), row))
                .collect::<HashMap<_, _>>();
            self.inventory_initialized.get() && current.len() == rows.len()
                && rows.iter().all(|row| current_by_reference.get(&row.branch.full_reference())
                    .is_some_and(|existing| *existing == row))
        };
        self.available_count.set(available_count);
        if unchanged { return false; }

        let mut current = self.inventory.borrow_mut();
        let mut reusable = std::mem::take(&mut *current).into_iter()
            .map(|row| (row.branch.full_reference(), row))
            .collect::<HashMap<_, _>>();
        let mut next = rows.into_iter().map(|row| {
            let reference = row.branch.full_reference();
            match reusable.remove(&reference) {
                Some(previous) if previous == row => previous,
                _ => row,
            }
        }).collect::<Vec<_>>();
        next.sort_by_key(|row| row.branch.full_reference());
        *current = next;
        self.inventory_initialized.set(true);
        *self.entry_cache.borrow_mut() = None;
        true
    }

    pub fn has_inventory(&self) -> bool {
        self.inventory_initialized.get()
    }

    pub fn available_count(&self) -> usize {
        self.available_count.get()
    }

    pub fn matched_count(&self) -> usize {
        let needle = self.last_query.borrow().as_deref().unwrap_or_default().to_owned();
        self.inventory.borrow().iter().filter(|row| branch_matches_query(row, &needle)).count()
    }

    pub fn is_active(&self) -> bool {
        self.active.get()
    }

    pub fn close(&self) {
        self.active.set(false);
    }

    pub fn can_select(&self, displayed: &str, current: &str) -> bool {
        self.is_active() && displayed == current
    }

    #[cfg(feature = "kit-interaction-smoke")]
    #[allow(dead_code)]
    pub fn take_rendered(&self) -> Vec<usize> {
        std::mem::take(&mut *self.rendered.borrow_mut())
    }

    pub fn entries(&self) -> Rc<Vec<BranchPickerEntry>> {
        if let Some(entries) = self.entry_cache.borrow().as_ref() { return entries.clone(); }
        let searching = self.last_query.borrow().as_ref().is_some_and(|query| !query.is_empty());
        let needle = self.last_query.borrow().as_deref().unwrap_or_default().to_owned();
        let rows = self.inventory.borrow().iter().filter(|row| branch_matches_query(row, &needle))
            .cloned().collect();
        let collapsed = self.collapsed_folders.borrow().clone();
        let entries = Rc::new(grouped_branch_tree(rows, &collapsed, searching));
        *self.entry_cache.borrow_mut() = Some(entries.clone());
        entries
    }

    /// For a caller that filters its own rows.
    pub fn entries_for(&self, rows: Vec<FavoriteBranchRow>) -> Vec<BranchPickerEntry> {
        let searching = self.last_query.borrow().as_ref().is_some_and(|query| !query.is_empty());
        grouped_branch_tree(rows, &self.collapsed_folders.borrow(), searching)
    }

    pub fn toggle_folder(&self, key: &str, expected_collapsed: bool) -> bool {
        if !self.is_active() || self.last_query.borrow().as_ref().is_some_and(|query| !query.is_empty()) {
            return false;
        }
        let mut collapsed = self.collapsed_folders.borrow_mut();
        if collapsed.contains(key) != expected_collapsed { return false; }
        if expected_collapsed { collapsed.remove(key); } else { collapsed.insert(key.to_owned()); }
        *self.entry_cache.borrow_mut() = None;
        true
    }

    pub fn scroll_handle(&self) -> &UniformListScrollHandle {
        &self.scroll
    }
}

pub(super) fn render_branch_picker_results(
    id: &'static str,
    rows: Rc<Vec<BranchPickerRow>>,
    viewport: &BranchPickerViewport,
    select: impl Fn(&BranchPickerRow, &mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    let select = Rc::new(select);
    #[cfg(feature = "kit-interaction-smoke")]
    let rendered = viewport.rendered.clone();
    gpui::uniform_list(id, rows.len(), move |range, _, _| {
        range.map(|index| {
            #[cfg(feature = "kit-interaction-smoke")]
            rendered.borrow_mut().push(index);
            let row = rows[index].clone();
            let action = select.clone();
            ListItem::new(row.identity())
                .w_full().min_w_0().h(px(30.)).px_2().py_0().text_sm()
                .accessibility_label(row.label.clone())
                .child(div().min_w_0().truncate().child(row.label.clone()))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| action(&row, window, cx))
        }).collect::<Vec<_>>()
    }).track_scroll(viewport.scroll_handle()).flex_1().min_h_0().w_full().into_any_element()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FavoriteBranchRow {
    pub branch: BranchPickerRow,
    pub current: bool,
    pub favorite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum BranchPickerEntry {
    Heading(&'static str, usize),
    Branch(FavoriteBranchRow),
    NestedBranch(FavoriteBranchRow, usize),
    Folder { key: String, segment: String, full_path: String, depth: usize, collapsed: bool },
}

fn branch_matches_query(row: &FavoriteBranchRow, needle: &str) -> bool {
    if needle.is_empty() { return true; }
    let lower = row.branch.name.to_lowercase();
    let typed = format!("{}:{lower}", if row.branch.remote { "remote" } else { "local" });
    lower.contains(needle) || typed.contains(needle)
}

/// Use a single grouping rule across the footer, Source Control and Graph.
#[cfg(test)]
fn grouped_branch_entries(rows: Vec<FavoriteBranchRow>) -> Vec<BranchPickerEntry> {
    grouped_branch_tree(rows, &HashSet::new(), false)
}

/// Current remains top-level. Favorites and ordinary refs form independent
/// local and remote path trees. Searching bypasses collapse and shows full paths.
fn grouped_branch_tree(
    mut rows: Vec<FavoriteBranchRow>, collapsed: &HashSet<String>, searching: bool,
) -> Vec<BranchPickerEntry> {
    rows.sort_by(|a, b| b.current.cmp(&a.current)
        .then(b.favorite.cmp(&a.favorite))
        .then(a.branch.remote.cmp(&b.branch.remote))
        .then_with(|| a.branch.name.cmp(&b.branch.name)));
    let mut entries = Vec::new();
    for (label, group) in [("Current branch", 0), ("Favorite Branches", 1),
        ("Local branches", 2), ("Remote branches", 3)] {
        let members = rows.iter().filter(|row| {
            let index = if row.current { 0 } else if row.favorite { 1 } else if row.branch.remote { 3 } else { 2 };
            index == group
        });
        let count = members.clone().count();
        if count > 0 {
            entries.push(BranchPickerEntry::Heading(label, count));
            if group == 0 || searching {
                entries.extend(members.cloned().map(BranchPickerEntry::Branch));
                continue;
            }
            if group == 1 {
                for (remote, key_namespace, label) in [
                    (false, "favorite-local", "Local branches"),
                    (true, "favorite-remote", "Remote branches"),
                ] {
                    let favorite_members = members.clone().filter(|row| row.branch.remote == remote);
                    let favorite_count = favorite_members.clone().count();
                    if favorite_count == 0 { continue; }
                    entries.push(BranchPickerEntry::Heading(label, favorite_count));
                    append_branch_tree(&mut entries, favorite_members, collapsed, key_namespace);
                }
            } else {
                let key_namespace = if group == 3 { "remote" } else { "local" };
                append_branch_tree(&mut entries, members, collapsed, key_namespace);
            }
        }
    }
    entries
}

fn append_branch_tree<'a>(
    entries: &mut Vec<BranchPickerEntry>,
    members: impl Iterator<Item = &'a FavoriteBranchRow>,
    collapsed: &HashSet<String>,
    key_namespace: &str,
) {
    let mut seen = HashSet::new();
    for row in members {
        let parts: Vec<&str> = row.branch.name.split('/').collect();
        let mut prefix = String::new();
        let mut hidden = false;
        for (depth, segment) in parts.iter().take(parts.len().saturating_sub(1)).enumerate() {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(segment);
            let key = format!("{key_namespace}:{prefix}");
            let is_collapsed = collapsed.contains(&key);
            if seen.insert(key.clone()) {
                entries.push(BranchPickerEntry::Folder {
                    key, segment: (*segment).to_owned(), full_path: prefix.clone(), depth, collapsed: is_collapsed,
                });
            }
            if is_collapsed { hidden = true; break; }
        }
        if !hidden {
            entries.push(BranchPickerEntry::NestedBranch(row.clone(), parts.len().saturating_sub(1)));
        }
    }
}

/// Opens the right-click menu of a row at the pointer.
pub(super) type BranchRowContextMenu = Rc<dyn Fn(&BranchPickerRow, gpui::Point<gpui::Pixels>, &mut Window, &mut App)>;

/// The star is a sibling of the Kit ListItem, not a nested selection action:
/// changing a favorite cannot select a branch or initiate checkout.
pub(super) fn render_favorite_branch_picker_results(
    id: &'static str,
    entries: Rc<Vec<BranchPickerEntry>>,
    viewport: &Rc<BranchPickerViewport>,
    allow_favorites: bool,
    favorite_enabled: bool,
    select: impl Fn(&BranchPickerRow, &mut Window, &mut App) + 'static,
    toggle: impl Fn(&FavoriteBranchRow, &mut Window, &mut App) + 'static,
    tree_changed: impl Fn(&mut App) + 'static,
    context_menu: Option<BranchRowContextMenu>,
) -> gpui::AnyElement {
    let select = Rc::new(select);
    let toggle = Rc::new(toggle);
    let tree_changed = Rc::new(tree_changed);
    let tree_viewport = viewport.clone();
    #[cfg(feature = "kit-interaction-smoke")]
    let rendered = viewport.rendered.clone();
    gpui::uniform_list(id, entries.len(), move |range, _, cx| {
        let locale = crate::native_ui_language::ui_locale(cx);
        range.map(|index| {
            #[cfg(feature = "kit-interaction-smoke")]
            rendered.borrow_mut().push(index);
            match &entries[index] {
                BranchPickerEntry::Heading(label, count) => {
                    div().id(("branch-picker-heading", index)).h(px(30.)).w_full()
                        .flex().items_center().px_2().text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(alera_gpui_desktop::visual_tokens::MUTED))
                        .child(format!("{} · {count}", tr(locale, label))).into_any_element()
                }
                BranchPickerEntry::Folder { key, segment, full_path, depth, collapsed } => {
                    let key = key.clone();
                    let full_path = full_path.clone();
                    let collapsed = *collapsed;
                    let tree_viewport = tree_viewport.clone();
                    let tree_changed = tree_changed.clone();
                    ListItem::new(format!("branch-folder:{key}")).w_full().min_w_0().h(px(30.)).py_0()
                        .pl(px(8. + (*depth).min(8) as f32 * 14.)).text_sm()
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(full_path.clone()).build(window, cx)
                        })
                        .accessibility_label(tr_message(locale, &format!("{} folder {key}", if collapsed { tr(locale, "Expand") } else { tr(locale, "Collapse") })))
                        .child(div().flex().items_center().gap_1().min_w_0()
                            .child(crate::native_components::icon(
                                if collapsed { crate::native_components::UiIcon::ChevronRight } else { crate::native_components::UiIcon::ChevronDown },
                                12., alera_gpui_desktop::visual_tokens::MUTED))
                            .child(div().min_w_0().truncate().child(segment.clone())))
                        .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, _, cx| {
                            if tree_viewport.toggle_folder(&key, collapsed) { tree_changed(cx); }
                        }).into_any_element()
                }
                BranchPickerEntry::Branch(row) | BranchPickerEntry::NestedBranch(row, _) => {
                    let depth = match &entries[index] { BranchPickerEntry::NestedBranch(_, depth) => *depth, _ => 0 };
                    let row = row.clone();
                    let branch = row.branch.clone();
                    let select = select.clone();
                    let toggle = toggle.clone();
                    let identity = branch.identity();
                    let label = branch.label.clone();
                    let full_name = branch.name.clone();
                    let display = if depth > 0 { branch.name.rsplit('/').next().unwrap_or(&branch.name).to_owned() } else { label.clone() };
                    let tooltip = if row.favorite { "Remove From Favorites" } else { "Add To Favorites" };
                    let context = context_menu.clone().map(|open| (open, branch.clone()));
                    div().id(identity.clone()).w_full().min_w_0().h(px(30.))
                        .flex().items_center().gap_1()
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(full_name.clone()).build(window, cx)
                        })
                        .when_some(context, |item, (open, branch)| item.on_mouse_down(
                            gpui::MouseButton::Right,
                            move |event, window, cx| {
                                cx.stop_propagation();
                                open(&branch, event.position, window, cx);
                            },
                        ))
                        .child(ListItem::new("select-branch").flex_1().min_w_0()
                            .h_full().px_2().pl(px(8. + depth.min(8) as f32 * 14.)).py_0().text_sm().selected(row.current)
                            .accessibility_label(label.clone())
                            .child(div().min_w_0().truncate().child(display))
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
                            .on_click(move |_, window, cx| select(&branch, window, cx)))
                        .when(allow_favorites, |item| item.child(
                            Button::new(format!("{identity}:favorite")).small().ghost()
                                .label(if row.favorite { "★" } else { "☆" })
                                .selected(row.favorite).disabled(!favorite_enabled)
                                .tooltip(tooltip)
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    if favorite_enabled { toggle(&row, window, cx); }
                                })
                        )).into_any_element()
                }
            }
        }).collect::<Vec<_>>()
    }).track_scroll(viewport.scroll_handle()).flex_1().min_h_0().w_full().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_identity_distinguishes_same_named_local_and_remote_refs() {
        let local = BranchPickerRow { name: "origin/topic".into(), remote: false, label: "Local".into() };
        let mut remote = local.clone();
        remote.remote = true;
        assert_ne!(local.identity(), remote.identity());
    }

    #[test]
    fn current_favorite_local_and_remote_groups_are_distinct_and_complete() {
        let row = |name: &str, remote, current, favorite| FavoriteBranchRow {
            branch: BranchPickerRow { name: name.into(), remote, label: name.into() },
            current, favorite,
        };
        let rows = grouped_branch_entries(vec![
            row("origin/topic", true, false, false), row("topic", false, false, true),
            row("main", false, true, true), row("aaa", false, false, false),
        ]);
        let names = rows.iter().filter_map(|entry| match entry {
            BranchPickerEntry::Branch(row) | BranchPickerEntry::NestedBranch(row, _) => Some(row.branch.reference()),
            _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(names, ["main", "topic", "aaa", "refs/remotes/origin/topic"]);
        assert_eq!(rows.iter().filter(|entry| matches!(entry, BranchPickerEntry::Heading(_, _))).count(), 5);
    }

    #[test]
    fn nested_folders_collapse_only_their_namespace_and_search_reveals_matches() {
        let row = |name: &str, remote, current, favorite| FavoriteBranchRow {
            branch: BranchPickerRow { name: name.into(), remote, label: name.into() }, current, favorite,
        };
        let rows = vec![
            row("main", false, true, false), row("feat/pinned", false, false, true),
            row("feat/deep/a", false, false, false), row("feat/deep/b", false, false, false),
            row("feat/a", true, false, false), row("other", false, false, false),
        ];
        let viewport = BranchPickerViewport::new();
        viewport.update_inventory(rows.clone(), rows.len());
        viewport.sync_query("");
        let initial = viewport.entries();
        assert!(initial.iter().any(|entry| matches!(entry, BranchPickerEntry::Folder { key, depth: 1, .. } if key == "local:feat/deep")));
        assert!(viewport.toggle_folder("local:feat", false));
        assert!(!viewport.toggle_folder("local:feat", false));
        let collapsed = viewport.entries();
        assert!(!collapsed.iter().any(|entry| matches!(entry, BranchPickerEntry::NestedBranch(row, _) if row.branch.name.starts_with("feat/deep/"))));
        assert!(collapsed.iter().any(|entry| matches!(entry, BranchPickerEntry::NestedBranch(row, _) if row.favorite && row.branch.name == "feat/pinned")));
        assert!(collapsed.iter().any(|entry| matches!(entry, BranchPickerEntry::NestedBranch(row, _) if row.branch.remote && row.branch.name == "feat/a")));
        viewport.sync_query("deep");
        assert_eq!(viewport.entries().iter().filter(|entry| matches!(entry, BranchPickerEntry::Branch(_))).count(), 2);
        assert!(!viewport.toggle_folder("local:feat", true));
        viewport.sync_query("");
        assert!(viewport.toggle_folder("local:feat", true));
        assert_eq!(viewport.entries().as_ref(), initial.as_ref());
    }

    #[test]
    fn favorite_local_and_remote_paths_are_nested_and_collapse_independently() {
        let row = |name: &str, remote, favorite| FavoriteBranchRow {
            branch: BranchPickerRow { name: name.into(), remote, label: name.into() },
            current: false, favorite,
        };
        let rows = vec![
            row("feat/same", false, true),
            row("feat/same", true, true),
            row("feat/ordinary", false, false),
        ];
        let viewport = BranchPickerViewport::new();
        viewport.update_inventory(rows.clone(), rows.len());
        viewport.sync_query("");
        let initial = viewport.entries();
        assert!(initial.iter().any(|entry| matches!(entry, BranchPickerEntry::Folder { key, .. } if key == "favorite-local:feat")));
        assert!(initial.iter().any(|entry| matches!(entry, BranchPickerEntry::Folder { key, .. } if key == "favorite-remote:feat")));
        assert!(initial.iter().any(|entry| matches!(entry, BranchPickerEntry::Folder { key, .. } if key == "local:feat")));

        assert!(viewport.toggle_folder("favorite-local:feat", false));
        let local_favorite_collapsed = viewport.entries();
        assert!(!local_favorite_collapsed.iter().any(|entry| matches!(entry, BranchPickerEntry::NestedBranch(row, _) if row.favorite && !row.branch.remote)));
        assert!(local_favorite_collapsed.iter().any(|entry| matches!(entry, BranchPickerEntry::NestedBranch(row, _) if row.favorite && row.branch.remote)));
        assert!(local_favorite_collapsed.iter().any(|entry| matches!(entry, BranchPickerEntry::NestedBranch(row, _) if !row.favorite && !row.branch.remote)));

        viewport.sync_query("same");
        let searched = viewport.entries();
        assert!(searched.iter().any(|entry| matches!(entry, BranchPickerEntry::Branch(row) if row.branch.name == "feat/same" && !row.branch.remote)));
        assert!(searched.iter().any(|entry| matches!(entry, BranchPickerEntry::Branch(row) if row.branch.name == "feat/same" && row.branch.remote)));
    }

    #[test]
    fn inventory_updates_by_full_ref_and_preserves_query_scroll_and_folders() {
        let row = |name: &str, remote, favorite| FavoriteBranchRow {
            branch: BranchPickerRow { name: name.into(), remote, label: name.into() },
            current: false, favorite,
        };
        let local_same = row("feature/same", false, true);
        let remote_same = row("feature/same", true, true);
        assert_eq!(local_same.branch.full_reference(), "refs/heads/feature/same");
        assert_eq!(remote_same.branch.full_reference(), "refs/remotes/feature/same");
        let first = vec![local_same.clone(), remote_same.clone(), row("feature/docs", false, false)];
        let viewport = BranchPickerViewport::new();
        assert!(viewport.update_inventory(first.clone(), 3));
        viewport.sync_query("");
        assert!(viewport.toggle_folder("favorite-local:feature", false));
        viewport.sync_query("same");
        let cached_entries = viewport.entries();
        let scroll = viewport.scroll_handle() as *const _;

        assert!(!viewport.update_inventory(vec![first[2].clone(), remote_same.clone(), local_same], 3));
        assert!(Rc::ptr_eq(&cached_entries, &viewport.entries()));
        assert_eq!(viewport.last_query.borrow().as_deref(), Some("same"));
        assert!(viewport.collapsed_folders.borrow().contains("favorite-local:feature"));
        assert_eq!(scroll, viewport.scroll_handle() as *const _);

        assert!(viewport.update_inventory(vec![
            remote_same,
            row("feature/docs", false, false),
            row("feature/new", false, true),
        ], 3));
        assert_eq!(viewport.matched_count(), 1);
        let updated_entries = viewport.entries();
        assert!(updated_entries.iter().any(|entry| matches!(entry,
            BranchPickerEntry::Branch(row) if row.branch.remote && row.branch.name == "feature/same")));
        assert!(!updated_entries.iter().any(|entry| matches!(entry,
            BranchPickerEntry::Branch(row) if !row.branch.remote && row.branch.name == "feature/same")));
        assert_eq!(viewport.available_count(), 3);
        assert_eq!(viewport.last_query.borrow().as_deref(), Some("same"));
        assert!(viewport.collapsed_folders.borrow().contains("favorite-local:feature"));
        assert_eq!(scroll, viewport.scroll_handle() as *const _);

        viewport.sync_query("");
        let expanded_view = viewport.entries();
        assert!(expanded_view.iter().any(|entry| matches!(entry,
            BranchPickerEntry::Folder { key, collapsed: true, .. } if key == "favorite-local:feature")));
        assert!(!expanded_view.iter().any(|entry| matches!(entry,
            BranchPickerEntry::NestedBranch(row, _) if row.branch.name == "feature/new")));
        assert!(expanded_view.iter().any(|entry| matches!(entry,
            BranchPickerEntry::NestedBranch(row, _) if row.branch.name == "feature/docs")));
    }

    #[test]
    fn stale_query_or_closed_dialog_cannot_select_an_old_row() {
        let viewport = BranchPickerViewport::new();
        viewport.sync_query("Topic");
        assert!(viewport.can_select("Topic", "Topic"));
        assert!(!viewport.can_select("Topic", "new"));
        viewport.sync_query(" topic ");
        assert_eq!(viewport.last_query.borrow().as_deref(), Some("topic"));
        viewport.close();
        assert!(!viewport.can_select("Topic", "Topic"));
    }
}
