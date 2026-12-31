//! Frame costs of the real Workbench, only in the isolated smoke build.
use std::{cell::RefCell, time::{Duration, Instant}};

#[derive(Clone, Copy)]
pub(super) enum Cost {
    /// Building the element tree of the whole Workbench.
    WorkbenchRender,
    /// Projecting the VT grid into styled rows.
    TerminalRows,
    /// Shaping the text of painted rows.
    RowPlan,
    /// Building the element tree of the status bar.
    StatusBarRender,
    /// Building the element tree of the right sidebar.
    RightSidebarRender,
}

thread_local! {
    static COSTS: RefCell<[(u32, Duration); 5]> = Default::default();
}

pub(super) struct Timer(Cost, Instant);

pub(super) fn timer(cost: Cost) -> Timer {
    Timer(cost, Instant::now())
}

impl Drop for Timer {
    fn drop(&mut self) {
        let spent = self.1.elapsed();
        COSTS.with_borrow_mut(|costs| {
            let (count, total) = &mut costs[self.0 as usize];
            *count += 1;
            *total += spent;
        });
    }
}

pub(super) fn take() -> [(u32, Duration); 5] {
    COSTS.take()
}
