//! A selection that stays on its text while the terminal goes on printing.
use crate::vt_screen::VtScreen;
use std::cell::Cell;
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long a program may take to draw the selected text again. It erases a
/// line before it writes it, and Ctrl+C must not interrupt it in between.
const REDRAW: Duration = Duration::from_millis(500);

/// A row that keeps its number while newer output pushes it up.
type Place = (i64, u16);

/// The first and last selected cell, and the text they held when the user
/// selected it. Rows are found again by their number, and by their text when
/// a program moved them itself.
#[derive(Debug, Clone)]
pub(super) struct TextAnchor {
    epoch: (u64, Option<u64>),
    columns: u16,
    from: Place,
    to: Place,
    pub(super) rectangle: bool,
    pub(super) dragged: bool,
    /// A word or a line, which a drag does not extend.
    pub(super) fixed: bool,
    /// Everything the terminal holds. Later output does not change it.
    whole: bool,
    rows: Vec<(String, bool)>,
    /// How far the text moved since it was selected.
    moved: Cell<i64>,
    /// The row number at the top of the view, as of the last look.
    top: Cell<i64>,
    scrolled: Cell<i64>,
    seen: Cell<u64>,
    intact: Cell<bool>,
    missing_since: Cell<Option<Instant>>,
    lost: Cell<bool>,
}

impl TextAnchor {
    fn new(screen: &VtScreen, from: Place, to: Place, rectangle: bool) -> Self {
        Self {
            epoch: screen.text_epoch(),
            columns: screen.dimensions().1,
            from,
            to,
            rectangle,
            dragged: false,
            fixed: false,
            whole: false,
            rows: Vec::new(),
            moved: Cell::new(0),
            top: Cell::new(top_row(screen)),
            scrolled: Cell::new(screen.scrolled_rows()),
            seen: Cell::new(screen.search_revision()),
            intact: Cell::new(true),
            missing_since: Cell::new(None),
            lost: Cell::new(false),
        }
    }

    pub(super) fn at_cell(screen: &VtScreen, row: usize, column: u16, rectangle: bool) -> Option<Self> {
        let (rows, columns) = screen.dimensions();
        if row >= usize::from(rows) {
            return None;
        }
        let place = (top_row(screen) + row as i64, column.min(columns.saturating_sub(1)));
        Some(Self::new(screen, place, place, rectangle))
    }

    /// The cells from one place in the view to another, selected at once.
    pub(super) fn at_range(screen: &VtScreen, from: (usize, u16), to: (usize, u16)) -> Self {
        let top = top_row(screen);
        let mut anchor = Self::new(screen, (top + from.0 as i64, from.1), (top + to.0 as i64, to.1), false);
        anchor.fixed = true;
        anchor.dragged = true;
        anchor.remember(screen);
        anchor
    }

    pub(super) fn at_everything(screen: &VtScreen) -> Self {
        let last = screen.scrolled_rows() + i64::from(screen.dimensions().0) - 1;
        let mut anchor = Self::new(screen, (i64::MIN, 0), (last, 0), false);
        anchor.fixed = true;
        anchor.dragged = true;
        anchor.whole = true;
        anchor
    }

    fn ordered(&self) -> (Place, Place) {
        let shift = |place: Place| (place.0.saturating_add(self.moved.get()), place.1);
        let (from, to) = (shift(self.from), shift(self.to));
        if from <= to { (from, to) } else { (to, from) }
    }

    fn columns_of(&self, row: i64) -> Option<Range<u16>> {
        let (first, last) = self.ordered();
        if self.columns == 0 || !(first.0..=last.0).contains(&row) {
            return None;
        }
        let (start, end) = if self.rectangle {
            (first.1.min(last.1), first.1.max(last.1))
        } else {
            (
                if row == first.0 { first.1 } else { 0 },
                if row == last.0 { last.1 } else { self.columns - 1 },
            )
        };
        Some(start..end.saturating_add(1).min(self.columns))
    }

    pub(super) fn visible_columns(&self, row: usize) -> Option<Range<u16>> {
        if self.whole || !self.dragged {
            return None;
        }
        self.columns_of(self.top.get() + row as i64)
    }

    pub(super) fn covers_whole_row(&self, row: usize) -> bool {
        self.whole && self.top.get() + row as i64 <= self.to.0
    }

    /// Moves the loose end of a drag. The other end stays on its text.
    pub(super) fn extend(&mut self, screen: &VtScreen, row: usize, column: u16) -> bool {
        if self.fixed || row >= usize::from(screen.dimensions().0) || !self.follow(screen, true) {
            return false;
        }
        let moved = self.moved.replace(0);
        self.from.0 += moved;
        self.to.0 += moved;
        let place = (self.top.get() + row as i64, column.min(self.columns.saturating_sub(1)));
        let changed = place != self.to;
        self.to = place;
        self.dragged |= place != self.from;
        if self.dragged {
            self.remember(screen);
        }
        changed
    }

    fn remember(&mut self, screen: &VtScreen) {
        let (first, last) = self.ordered();
        let base = screen.scrolled_rows();
        self.rows = (first.0..=last.0)
            .map(|row| {
                let text = self.columns_of(row).and_then(|columns| screen.cells_text(row - base, columns));
                (text.unwrap_or_default(), screen.row_wraps(row - base))
            })
            .collect();
        self.intact.set(true);
        self.missing_since.set(None);
    }

    /// The text as it was selected.
    pub(super) fn text(&self) -> String {
        let mut out = String::new();
        for (index, (row, wraps)) in self.rows.iter().enumerate() {
            let last = index + 1 == self.rows.len();
            if *wraps && !self.rectangle && !last {
                out.push_str(row);
                continue;
            }
            out.push_str(row.trim_end_matches(' '));
            if !last {
                out.push('\n');
            }
        }
        out
    }

    /// Finds the text again after output or scrolling. False once the
    /// selected text itself was changed or removed.
    pub(super) fn follow(&self, screen: &VtScreen, dragging: bool) -> bool {
        if self.lost.get() || self.epoch != screen.text_epoch() {
            return false;
        }
        self.top.set(top_row(screen));
        let revision = screen.search_revision();
        if self.whole || self.seen.replace(revision) == revision {
            return self.intact.get();
        }
        let scrolled = screen.scrolled_rows();
        let stayed = scrolled - self.scrolled.replace(scrolled);
        let found = if self.holds(screen, 0) { Some(0) } else { self.find(screen, stayed) };
        if let Some(moved) = found {
            self.moved.set(self.moved.get() + moved);
            self.missing_since.set(None);
        } else if !dragging && self.missing_since.get().is_none() {
            self.missing_since.set(Some(Instant::now()));
        }
        self.expire(Instant::now());
        self.intact.set(found.is_some() || dragging);
        self.intact.get()
    }

    /// Whether the text may still be copied although a redraw hides it.
    pub(super) fn is_being_redrawn(&self) -> bool {
        self.expire(Instant::now());
        !self.lost.get() && self.missing_since.get().is_some()
    }

    fn expire(&self, now: Instant) {
        if self.missing_since.get().is_some_and(|since| now.duration_since(since) > REDRAW) {
            self.lost.set(true);
        }
    }

    /// Whether the selected text stands `moved` rows further down.
    fn holds(&self, screen: &VtScreen, moved: i64) -> bool {
        let height = i64::from(screen.dimensions().0);
        let base = screen.scrolled_rows();
        let first = self.ordered().0 .0;
        if first + moved - base < -(screen.scrollback_available() as i64) {
            return false;
        }
        // Rows above the previous screen are history, which nothing rewrites.
        let skip = if moved == 0 { usize::try_from(base - height - first).unwrap_or(0) } else { 0 };
        self.rows.iter().enumerate().skip(skip).all(|(index, (text, _))| {
            let row = first + index as i64;
            self.columns_of(row)
                .and_then(|columns| screen.cells_text(row + moved - base, columns))
                .is_some_and(|now| now.trim_end_matches(' ') == text.trim_end_matches(' '))
        })
    }

    /// A program can move its lines without scrolling the terminal, or keep
    /// its lowest lines in place while the ones above scroll. Take the text up
    /// again only where there is no doubt about it.
    fn find(&self, screen: &VtScreen, stayed: i64) -> Option<i64> {
        let letters = self.rows.iter().flat_map(|(text, _)| text.chars()).filter(|c| !c.is_whitespace());
        if letters.take(3).count() < 3 {
            return None;
        }
        if stayed != 0 && self.holds(screen, stayed) {
            return Some(stayed);
        }
        let height = i64::from(screen.dimensions().0);
        let mut places = (-height..=height).filter(|moved| *moved != 0 && self.holds(screen, *moved));
        let place = places.next()?;
        places.next().is_none().then_some(place)
    }
}

fn top_row(screen: &VtScreen) -> i64 {
    screen.scrolled_rows() - screen.scrollback_offset() as i64
}

#[cfg(test)]
#[path = "terminal_text_anchor_tests.rs"]
mod tests;
