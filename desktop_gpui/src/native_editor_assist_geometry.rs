//! Where the box and the lines of a change go on screen.
use super::*;
use alera_gpui_desktop::editor::utf16_to_byte;
use alera_gpui_desktop::editor_assist_hunks::Hunk;
use std::collections::HashMap;

/// The toolbar under the new lines of the current change.
pub(super) const TOOLBAR_HEIGHT: f32 = 26.;

/// A change other than the current one, said at the side of its line.
pub(super) struct Marker {
    pub(super) index: usize,
    pub(super) top: Pixels,
    pub(super) removed: usize,
    pub(super) added: usize,
}

pub(super) struct AddedBlock {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) line_height: Pixels,
    pub(super) lines: Vec<String>,
}

/// What the layout was worked out from.
#[derive(PartialEq)]
pub(super) struct LayoutKey {
    version: u64,
    selection: std::ops::Range<usize>,
    anchor: (usize, usize),
    shown: Option<Shown>,
    tab: Option<(u64, PathBuf)>,
    /// The widget, which is mounted after the first frame of a tab.
    widget: Option<gpui::EntityId>,
}

/// What follows from the text, which is scanned only when one of the above
/// changes and not on every frame.
pub(super) struct Layout {
    pub(super) refused: Option<&'static str>,
    /// The current change, when it can be applied.
    pub(super) lines: Option<Hunk>,
    /// The other changes that have a place: index, widget bytes of the line
    /// they are at, whether that line is the one before, and their sizes.
    others: Vec<(usize, std::ops::Range<usize>, bool, usize, usize)>,
    /// The first and last selected line, counted from 1.
    pub(super) selected: Option<(usize, usize)>,
    /// The widget bytes of the range the box stays next to, and its first line.
    range: Option<std::ops::Range<usize>>,
    row: usize,
    pub(super) removed: Vec<std::ops::Range<usize>>,
    /// The last line that goes with the current change.
    last_removed: Option<std::ops::Range<usize>>,
    /// The widget bytes of the line at the change and of the one before it.
    at: Option<std::ops::Range<usize>>,
    previous: Option<std::ops::Range<usize>>,
}

/// What one frame draws, taken from the editor before anything is changed.
pub(super) struct Measured {
    pub(super) view: Bounds<Pixels>,
    /// The range the box stays next to, kept inside the view.
    pub(super) top: Pixels,
    pub(super) bottom: Pixels,
    pub(super) left: Pixels,
    pub(super) added: Option<AddedBlock>,
    pub(super) markers: Vec<Marker>,
}

impl AssistBox {
    /// The bounds of a range of the widget, once it has been laid out.
    fn bounds_of(
        &self,
        editor: &NativeEditor,
        range: std::ops::Range<usize>,
        cx: &gpui::App,
    ) -> Option<Bounds<Pixels>> {
        editor.assist_kit()?.read(cx).range_to_bounds(&range)
    }

    /// Follows the widget of the tab, which is made anew when the tab is.
    pub(super) fn watch_widget(
        &mut self,
        state: Option<gpui::Entity<editor_ui::KitEditorState>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = state else {
            (self.marks, self.watch) = (None, None);
            return;
        };
        if self
            .marks
            .as_ref()
            .is_some_and(|(id, _)| *id == state.entity_id())
        {
            return;
        }
        let marks = state.update(cx, |state, cx| {
            state.create_range_decorations_collection(Vec::new(), cx)
        });
        self.marks = Some((state.entity_id(), marks));
        self.watch = Some(cx.observe_in(&state, window, |_, _, window, cx| {
            cx.notify();
            // The new geometry is known after the editor has painted.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }));
        cx.on_next_frame(window, |_, _, cx| cx.notify());
    }

    pub(super) fn layout(&mut self, editor: &NativeEditor, cx: &gpui::App) -> Rc<Layout> {
        let key = LayoutKey {
            version: editor.assist_version(),
            selection: editor.assist_selection_bytes(),
            anchor: self.anchor,
            shown: self.shown.clone(),
            tab: editor.assist_tab(),
            widget: editor.assist_kit().map(|state| state.entity_id()),
        };
        if let Some((_, layout)) = self.layout.as_ref().filter(|(old, _)| *old == key) {
            return layout.clone();
        }
        let layout = Rc::new(self.work_out(editor, cx));
        self.layout = Some((key, layout.clone()));
        layout
    }

    fn work_out(&self, editor: &NativeEditor, cx: &gpui::App) -> Layout {
        let text = editor.assist_text();
        let row = |at: usize| {
            text.as_bytes()[..utf16_to_byte(text, at)]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count()
        };
        let (from, to) = editor.assist_selection();
        let placed = self.shown.is_some().then(|| self.placed(editor, cx));
        let refused = placed.as_ref().and_then(|placed| placed.refused);
        let (start, end) = self.anchor;
        let mut layout = Layout {
            refused,
            lines: None,
            others: Vec::new(),
            selected: (from != to).then(|| (row(from) + 1, row(to) + 1)),
            range: editor.assist_widget_range(start, end),
            row: row(start),
            removed: Vec::new(),
            last_removed: None,
            at: None,
            previous: None,
        };
        let shown = self.shown.as_ref();
        let (Some(shown), Some(placed)) = (shown, placed) else {
            return layout;
        };
        let Some(review) = &shown.review else {
            return layout;
        };
        // One pass over the file, however many changes there are.
        let places: Vec<(usize, usize)> = placed
            .lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| Some((index, (*line)?)))
            .collect();
        let first = places.iter().map(|(_, line)| line.saturating_sub(1)).min();
        let last = places
            .iter()
            .map(|(index, line)| line + review.hunks[*index].removed.len().max(1))
            .max();
        let (Some(first), Some(last)) = (first, last) else {
            return layout;
        };
        let rows: HashMap<usize, std::ops::Range<usize>> =
            editor.assist_line_ranges(first..last).into_iter().collect();
        for (index, line) in places {
            let hunk = &review.hunks[index];
            let after = line + hunk.removed.len();
            let removed = (line..after).filter_map(|row| rows.get(&row).cloned());
            layout.removed.extend(removed);
            let at = rows.get(&line).cloned();
            let previous = line.checked_sub(1).and_then(|row| rows.get(&row).cloned());
            if index == shown.current {
                layout.row = line;
                layout.last_removed = (after > line)
                    .then(|| rows.get(&(after - 1)).cloned())
                    .flatten();
                layout.range = at.clone().or_else(|| previous.clone());
                (layout.at, layout.previous) = (at, previous);
                layout.lines = Some(hunk.clone());
            } else if let Some((range, below)) = at
                .map(|range| (range, false))
                .or_else(|| previous.map(|range| (range, true)))
            {
                let (removed, added) = (hunk.removed.len(), hunk.added.len());
                layout.others.push((index, range, below, removed, added));
            }
        }
        layout
    }

    /// Where the box and the change go. `None` before the file is on screen.
    pub(super) fn measure(
        &self,
        editor: &NativeEditor,
        layout: &Layout,
        cx: &gpui::App,
    ) -> Option<Measured> {
        let view = editor.assist_bounds(cx)?;
        let rect = layout
            .range
            .clone()
            .and_then(|range| self.bounds_of(editor, range, cx));
        let (top, bottom, left) = match rect {
            Some(rect) => (rect.top(), rect.bottom(), rect.left()),
            None => {
                // Scrolled out of view: the box stays at that edge.
                let above = editor
                    .assist_kit()
                    .and_then(|state| state.read(cx).visible_row_range())
                    .is_some_and(|rows| layout.row < rows.start);
                let edge = if above { view.top() } else { view.bottom() };
                (edge, edge, view.left())
            }
        };
        let mut measured = Measured {
            view,
            top: top.max(view.top()).min(view.bottom()),
            bottom: bottom.max(view.top()).min(view.bottom()),
            left,
            added: None,
            markers: Vec::new(),
        };
        measured.markers = layout
            .others
            .iter()
            .filter_map(|(index, range, below, removed, added)| {
                let bounds = self.bounds_of(editor, range.start..range.start, cx)?;
                let top = if *below {
                    bounds.bottom()
                } else {
                    bounds.top()
                };
                (top >= view.top() && top < view.bottom()).then_some(Marker {
                    index: *index,
                    top,
                    removed: *removed,
                    added: *added,
                })
            })
            .collect();
        measured.added = self.added_block(editor, view, layout, cx);
        if let Some(added) = &measured.added {
            // The box stays clear of the new lines too.
            measured.bottom = measured
                .bottom
                .max(added.bounds.bottom())
                .min(view.bottom());
        }
        Some(measured)
    }

    /// The new lines, after the last line that goes or before the line they
    /// come above.
    fn added_block(
        &self,
        editor: &NativeEditor,
        view: Bounds<Pixels>,
        layout: &Layout,
        cx: &gpui::App,
    ) -> Option<AddedBlock> {
        let lines = layout.lines.as_ref()?;
        let line_height = editor.assist_kit()?.read(cx).line_height()?;
        let next = layout.at.clone();
        let previous = || layout.previous.clone();
        let top = match (&layout.last_removed, &next) {
            (Some(last), _) => self.bounds_of(editor, last.clone(), cx)?.bottom(),
            (None, Some(next)) => self.bounds_of(editor, next.start..next.start, cx)?.top(),
            (None, None) => self.bounds_of(editor, previous()?, cx)?.bottom(),
        };
        if top < view.top() || top >= view.bottom() {
            return None;
        }
        let first = next.or_else(previous)?.start;
        let left = self
            .bounds_of(editor, first..first, cx)
            .map_or(view.left(), |bounds| bounds.left());
        let wanted = line_height * lines.added.len() as f32;
        Some(AddedBlock {
            bounds: Bounds {
                origin: point(left, top),
                size: gpui::size(
                    view.right() - left,
                    wanted.min(view.size.height * 0.4) + px(TOOLBAR_HEIGHT),
                ),
            },
            line_height,
            lines: lines
                .added
                .iter()
                .map(|line| line.trim_end_matches('\r').to_owned())
                .collect(),
        })
    }
}
