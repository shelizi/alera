//! Whether someone follows the end of a chat or reads further up. The list
//! alone goes back to following whenever its end comes into view, also when
//! only something above became shorter.
use super::chat_list::at_end;
use gpui::{px, FollowMode, ListState};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reader {
    #[default]
    End,
    /// They scrolled up, or nobody looks. Only they or the button lead back.
    Away,
    /// They scrolled to the end again.
    Back,
    /// Brought to a place, which may be the end. That is known once it was
    /// drawn, after so many frames.
    Placed(u8),
}

#[derive(Clone, Default)]
pub(super) struct ChatReader {
    state: Rc<Cell<Reader>>,
    /// Frames until the row above the view is measured again.
    cut: Rc<Cell<u8>>,
    /// Nobody scrolled since the end was left because nobody looked.
    rested: Rc<Cell<bool>>,
}

impl ChatReader {
    /// `moved` runs with every scroll of the reader.
    pub fn watch(&self, list: &ListState, moved: impl Fn() + 'static) {
        let (state, rested) = (self.state.clone(), self.rested.clone());
        list.set_scroll_handler(move |event, _, _| {
            moved();
            rested.set(false);
            if event.is_scrolled {
                state.set(Reader::Away);
            } else if state.get() != Reader::End {
                state.set(Reader::Back);
            }
        });
    }

    pub fn is_at_end(&self) -> bool {
        self.state.get() == Reader::End
    }

    pub fn follow(&self, list: &ListState) {
        self.state.set(Reader::End);
        self.rested.set(false);
        list.set_follow_mode(FollowMode::Tail);
        list.scroll_to_end();
    }

    /// Stays with what is on screen. False when the end was not followed.
    pub fn rest(&self, list: &ListState) -> bool {
        if !list.is_following_tail() {
            return false;
        }
        self.state.set(Reader::Away);
        self.rested.set(true);
        list.set_follow_mode(FollowMode::Normal);
        hold_first_row(list);
        true
    }

    pub fn is_rested(&self) -> bool {
        self.rested.get()
    }

    /// The list was scrolled to where reading goes on.
    pub fn placed(&self) {
        self.state.set(Reader::Placed(3));
    }

    /// The place was at the end in an earlier start.
    pub fn restored(&self) {
        self.state.set(Reader::Away);
        self.rested.set(true);
    }

    pub fn cut(&self) {
        self.cut.set(2);
    }

    /// Call with every frame, before the list. True when it needs another one.
    pub fn tend(&self, list: &ListState) -> bool {
        // Dragging the scrollbar tells the scroll handler nothing.
        if list.is_scrollbar_dragging() {
            if at_end(list) {
                self.follow(list);
            } else {
                self.state.set(Reader::Away);
                self.rested.set(false);
                if list.is_following_tail() {
                    list.set_follow_mode(FollowMode::Normal);
                    hold_first_row(list);
                }
            }
            return false;
        }
        match self.state.get() {
            Reader::Back => self.follow(list),
            Reader::Away if list.is_following_tail() => {
                list.set_follow_mode(FollowMode::Normal);
                hold_first_row(list);
            }
            Reader::Placed(0) => {
                self.state.set(Reader::Away);
                if at_end(list) {
                    self.follow(list);
                }
            }
            Reader::Placed(frames) => self.state.set(Reader::Placed(frames - 1)),
            Reader::End | Reader::Away => {}
        }
        match self.cut.get() {
            0 => {}
            1 => {
                self.cut.set(0);
                if list.logical_scroll_top().offset_in_item < px(0.) {
                    // The same place, told by the row that is really there.
                    // Up first: from here the list cannot go down.
                    list.scroll_by(px(-1.));
                    list.scroll_by(px(1.));
                }
            }
            frames => self.cut.set(frames - 1),
        }
        self.cut.get() > 0 || matches!(self.state.get(), Reader::Placed(_))
    }
}

/// At its end the list knows no row, so whatever is added would move the rest.
pub(super) fn hold_first_row(list: &ListState) {
    let height = list.viewport_bounds().size.height;
    if height > px(0.) && list.logical_scroll_top().item_ix >= list.item_count() {
        list.scroll_by(-height);
    }
}
