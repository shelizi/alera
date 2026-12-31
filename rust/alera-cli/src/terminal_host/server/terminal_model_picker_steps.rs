//! Decides the next key in the model menu of an Agent. Enter is only pressed on
//! the row and the thinking level that were asked for.
use super::terminal_model_choices::{level_of, level_rank, same_name};
use super::terminal_model_picker::{OpenPicker, Page};

// The apps translate these sentences, so each is a key of their catalog.
pub(super) const NOT_OPENED: &str = "The Agent menu did not open in time.";
pub(super) const NOT_READ: &str = "Could not tell which menu row is selected.";
pub(super) const NOT_FOUND: &str = "The Agent menu does not list this model.";
pub(super) const LEVEL_NOT_OFFERED: &str = "This model does not offer this thinking level.";
pub(super) const LEVEL_UNKNOWN: &str =
    "The current thinking level could not be read. Choose one too.";
pub(super) const MODES_CHANGE: &str = "Fast Mode or Priority would change with this model.";
pub(super) const NOT_FREE: &str = "This choice is no longer free.";
pub(super) const OTHER_MENU: &str = "The Agent opened another menu than expected.";
pub(super) const STAYED_OPEN: &str = "The Agent menu did not close. Check the Terminal.";
pub(super) const OTHER_QUESTION: &str = "The Agent shows another question. Check the Terminal.";
pub(super) const TERMINAL_CLOSED: &str = "The Terminal closed before the switch.";
pub(super) const KEY_REFUSED: &str = "The Terminal did not take the key.";

const MAX_MOVES: usize = 120;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PickerTarget {
    /// Its ID and name. Without it the present model stays.
    pub model: Option<(String, String)>,
    pub effort: Option<String>,
    /// The present level, which stays when none was asked for.
    pub keep: Option<String>,
    /// It was offered as free of charge.
    pub free: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PickerProgress {
    seen: bool,
    moves: usize,
    kept: Option<&'static str>,
    modes: (bool, bool),
    at_bottom: bool,
    searched: bool,
    /// Whether the last level key went up.
    more: Option<bool>,
    /// The model that was confirmed on the first page of Codex.
    pub chosen: Option<String>,
    advanced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PickerAction {
    /// The screen is not fully drawn yet.
    Wait,
    Key(&'static str),
    Type(String),
    Enter {
        last: bool,
    },
    Fail(&'static str),
}

use PickerAction::{Enter, Fail, Key, Type, Wait};

fn go_to(at: &[usize], selected: usize, next: &mut PickerProgress) -> Option<PickerAction> {
    let target = at.iter().min_by_key(|row| row.abs_diff(selected))?;
    if *target == selected {
        return None;
    }
    Some(step(*target > selected, next, NOT_FOUND))
}

fn step(down: bool, next: &mut PickerProgress, missing: &'static str) -> PickerAction {
    next.moves += 1;
    if next.moves > MAX_MOVES {
        return Fail(missing);
    }
    Key(if down { "Down" } else { "Up" })
}

/// A long list shows only a part. First to its end, then to its beginning.
fn look_on(picker: &OpenPicker, next: &mut PickerProgress, missing: &'static str) -> PickerAction {
    next.at_bottom |= !picker.below;
    if !next.at_bottom {
        step(true, next, missing)
    } else if picker.above {
        step(false, next, missing)
    } else {
        Fail(missing)
    }
}

/// None when the level is already right.
fn set_level(
    present: Option<&'static str>,
    wanted: Option<&str>,
    next: &mut PickerProgress,
) -> Option<PickerAction> {
    let (present, wanted) = match (present, wanted) {
        (None, None) => return None,
        (None, Some(_)) => return Some(Fail(LEVEL_NOT_OFFERED)),
        (Some(_), None) => return Some(Fail(LEVEL_UNKNOWN)),
        (Some(present), Some(wanted)) if present == wanted => return None,
        (Some(present), Some(wanted)) => (level_rank(present), level_rank(wanted)),
    };
    let more = wanted > present;
    // It went past the wanted level, so the model does not have it.
    if next.more.is_some_and(|before| before != more) {
        return Some(Fail(LEVEL_NOT_OFFERED));
    }
    next.more = Some(more);
    next.moves += 1;
    if next.moves > MAX_MOVES {
        return Some(Fail(LEVEL_NOT_OFFERED));
    }
    Some(Key(if more { "Right" } else { "Left" }))
}

/// What to do on this screen, and the progress once that was done.
pub(super) fn next_action(
    picker: &OpenPicker,
    target: &PickerTarget,
    progress: &PickerProgress,
) -> (PickerAction, PickerProgress) {
    let mut next = progress.clone();
    let action = decide(picker, target, &mut next);
    (action, next)
}

fn decide(picker: &OpenPicker, target: &PickerTarget, next: &mut PickerProgress) -> PickerAction {
    let rows = &picker.rows;
    let mut chosen = (0..rows.len()).filter(|at| rows[*at].selected);
    let (Some(selected), None) = (chosen.next(), chosen.next()) else {
        return Wait;
    };
    if !next.seen {
        next.seen = true;
        next.modes = picker.modes;
        next.kept = picker.level.filter(|_| rows[selected].current);
    }
    let find = |fits: &dyn Fn(usize) -> bool| (0..rows.len()).filter(|at| fits(*at)).collect();
    let models: Vec<usize> = find(&|at| match &target.model {
        Some((id, name)) => same_name(&rows[at].label, name) || same_name(&rows[at].label, id),
        None => rows[at].current,
    });
    let wanted = target.effort.as_deref();
    match &picker.page {
        Page::CodexQuick | Page::CodexModel => {
            if next.chosen.is_some() {
                return Wait;
            }
            if models.is_empty() && picker.page == Page::CodexQuick {
                let all: Vec<usize> = find(&|at| same_name(&rows[at].label, "All models"));
                if !all.is_empty() {
                    return go_to(&all, selected, next).unwrap_or(Enter { last: false });
                }
            }
            if models.is_empty() {
                return look_on(picker, next, NOT_FOUND);
            }
            if let Some(action) = go_to(&models, selected, next) {
                return action;
            }
            next.chosen = Some(rows[selected].label.clone());
            next.at_bottom = false;
            Enter { last: false }
        }
        Page::CodexEffort { .. } | Page::CodexAdvanced => {
            let expected = match (&picker.page, &next.chosen) {
                (Page::CodexEffort { model }, Some(chosen)) => same_name(model, chosen),
                (_, chosen) => chosen.is_some() && next.advanced,
            };
            if !expected {
                return Fail(OTHER_MENU);
            }
            let Some(wanted) = wanted.or(target.keep.as_deref()) else {
                return Fail(LEVEL_UNKNOWN);
            };
            let levels: Vec<usize> = find(&|at| level_of(&rows[at].label) == Some(wanted));
            if !levels.is_empty() {
                return go_to(&levels, selected, next).unwrap_or(Enter { last: true });
            }
            let further: Vec<usize> = find(&|at| {
                let label = rows[at].label.trim_end_matches(['…', '.']);
                same_name(label, "More reasoning")
            });
            if !further.is_empty() && level_rank(wanted) > level_rank("xhigh") {
                if let Some(action) = go_to(&further, selected, next) {
                    return action;
                }
                next.advanced = true;
                next.at_bottom = false;
                return Enter { last: false };
            }
            look_on(picker, next, LEVEL_NOT_OFFERED)
        }
        Page::Agy => {
            if models.is_empty() {
                return look_on(picker, next, NOT_FOUND);
            }
            if let Some(action) = go_to(&models, selected, next) {
                return action;
            }
            // A model without levels has none to keep.
            let kept = next.kept.or(target.keep.as_deref().and_then(level_of));
            let wanted = wanted.or(kept.filter(|_| !picker.levels.is_empty()));
            if wanted.is_some_and(|wanted| !picker.levels.contains(&wanted)) {
                return Fail(LEVEL_NOT_OFFERED);
            }
            set_level(picker.level, wanted, next).unwrap_or(Enter { last: true })
        }
        Page::Devin => {
            let Some((_, name)) = &target.model else {
                return Fail(NOT_FOUND);
            };
            if models.is_empty() {
                if next.searched {
                    return look_on(picker, next, NOT_FOUND);
                }
                next.searched = true;
                return Type(name.clone());
            }
            if let Some(action) = go_to(&models, selected, next) {
                return action;
            }
            let present = rows[selected].level.as_deref();
            let level = present.and_then(level_of);
            if present.is_some() && level.is_none() {
                return Fail(LEVEL_NOT_OFFERED);
            }
            if let Some(action) = set_level(level, wanted, next) {
                return action;
            }
            if picker.modes != next.modes {
                Fail(MODES_CHANGE)
            } else if target.free && !picker.free {
                Fail(NOT_FREE)
            } else {
                Enter { last: true }
            }
        }
    }
}
