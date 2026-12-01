use gpui::{div, prelude::*, px, App, IntoElement, UniformListScrollHandle, Window};
use gpui_kit::component::list::ListItem;
use std::{cell::{Cell, RefCell}, rc::Rc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BranchPickerRow {
    pub name: String,
    pub remote: bool,
    pub label: String,
}

impl BranchPickerRow {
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
    #[cfg(feature = "kit-interaction-smoke")]
    rendered: Rc<RefCell<Vec<usize>>>,
}

impl BranchPickerViewport {
    pub fn new() -> Self {
        Self {
            scroll: UniformListScrollHandle::new(),
            last_query: RefCell::new(None),
            active: Cell::new(true),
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
        }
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
