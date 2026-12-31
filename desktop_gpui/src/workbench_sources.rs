//! The source of the Workbench, for tests that look for code in it.

/// `main.rs` and every file split out of it, joined in one text.
pub(crate) const WORKBENCH_SOURCE: &str = concat!(
    include_str!("main.rs"),
);
