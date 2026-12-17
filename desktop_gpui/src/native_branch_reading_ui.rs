use super::*;
use alera_core::native_ai_assist_contract::{
    NativeAiAssistOperation::ReadingDiff, NativeAiAssistSnapshot,
};
use alera_gpui_desktop::{
    reading_diff::{branch_patch, generate},
    runtime_bridge::RuntimeCliBridge,
};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct Reading {
    stop: Arc<AtomicBool>,
    pending: bool,
    review: Option<(RuntimeCliBridge, NativeAiAssistSnapshot)>,
    result: Option<(String, Arc<Vec<String>>)>,
    show: bool,
    failure: Option<String>,
}
impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
enum Output {
    Review(RuntimeCliBridge, NativeAiAssistSnapshot),
    Done(String, Arc<Vec<String>>),
}
fn work(
    review: Option<(RuntimeCliBridge, NativeAiAssistSnapshot)>,
    source: String,
    stop: &AtomicBool,
) -> std::io::Result<Output> {
    let Some((bridge, s)) = review else {
        let bridge = RuntimeCliBridge::discover()?;
        let s = bridge.ai_assist_settings()?;
        if !s.enabled
            || !s.initialized
            || !s.operation_agent_available(ReadingDiff)
            || !s.operations.contains_key(&ReadingDiff)
            || !matches!(
                s.effective_operation_agent(ReadingDiff),
                "codex" | "claude" | "copilot" | "pi" | "grok"
            )
        {
            return Err(std::io::Error::other(
                "Enable AI Assist and select Codex, Claude, Copilot, Pi or Grok for Reading Diff",
            ));
        }
        return Ok(Output::Review(bridge, s));
    };
    let result = generate(
        source.as_bytes(),
        65536,
        &s.operations[&ReadingDiff].instructions,
        stop,
        |prompt, cancel| bridge.reading_diff_plan(s.revision, prompt, cancel),
    )?;
    let text = String::from_utf8(result.reading_diff)
        .map_err(|_| std::io::Error::other("Invalid reading diff"))?;
    let summary = format!(
        "{} · {}/{}",
        result.summary, result.retained_changed_lines, result.changed_lines
    );
    Ok(Output::Done(
        summary,
        Arc::new(text.lines().map(str::to_owned).collect()),
    ))
}
#[derive(Clone, Copy)]
enum Target {
    Range(u64),
    Graph,
    File,
}

impl Workbench {
    fn reading_state(&mut self, target: Target, ticket: u64) -> Option<&mut Reading> {
        match target {
            Target::Range(id) => self
                .git_branch_range_tabs
                .iter_mut()
                .find(|t| t.instance == id && t.file_request == ticket && !t.file_loading)
                .map(|t| &mut t.reading),
            Target::Graph | Target::File => (self.git_diff_request == ticket
                && !self.git_diff_loading)
                .then_some(&mut self.git_reading),
        }
    }

    fn reading_patch(&self, target: Target, ticket: u64) -> Option<&str> {
        if let Target::Range(id) = target {
            let tab = self
                .git_branch_range_tabs
                .iter()
                .find(|t| t.instance == id && t.file_request == ticket && !t.file_loading)?;
            return branch_patch(tab.text.as_deref()?);
        }
        if self.git_diff_request != ticket || self.git_diff_loading {
            return None;
        }
        let text = self.git_diff.as_deref()?;
        match target {
            Target::Graph
                if self.git_graph_compare_center
                    && self.git_graph_compare_selected.is_some()
                    && !self.git_branch_compare_loading =>
            {
                branch_patch(text)
            }
            Target::File if self.center_git_diff_is_current() => {
                let page = self.git_file_diff_paging.as_ref()?;
                alera_gpui_desktop::reading_diff::file_patch(
                    text,
                    page.start_line,
                    page.previous_starts.len(),
                    page.next_line,
                    page.scoped_all_changes.is_some()
                        || page.relative == std::path::Path::new(ALL_CHANGES_PREVIEW_PATH),
                )
            }
            _ => None,
        }
    }
    pub(crate) fn center_reading_ui(
        &self,
        graph: bool,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        let target = if graph { Target::Graph } else { Target::File };
        self.reading_controls(target, self.git_diff_request, &self.git_reading, cx)
    }

    fn run_reading(&mut self, target: Target, ticket: u64, confirm: bool, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let Some(raw) = self.reading_patch(target, ticket) else {
            return;
        };
        let source = if confirm {
            raw.to_owned()
        } else {
            String::new()
        };
        let Some(state) = self.reading_state(target, ticket) else {
            return;
        };
        if state.pending || confirm != state.review.is_some() {
            return;
        }
        let review = state.review.take();
        *state = Reading::default();
        state.pending = true;
        let stop = state.stop.clone();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let worker = stop.clone();
            let result = cx
                .background_spawn(async move { work(review, source, &worker) })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                let Some(state) = view
                    .reading_state(target, ticket)
                    .filter(|s| Arc::ptr_eq(&s.stop, &stop))
                else {
                    return;
                };
                state.pending = false;
                match result {
                    Ok(Output::Review(b, s)) => state.review = Some((b, s)),
                    Ok(Output::Done(summary, lines)) => {
                        state.result = Some((summary, lines));
                        state.show = true;
                    }
                    Err(e) => state.failure = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn reading_ui(
        &self,
        tab: &NativeBranchRangeTab,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        self.reading_controls(
            Target::Range(tab.instance),
            tab.file_request,
            &tab.reading,
            cx,
        )
    }
    fn reading_controls(
        &self,
        target: Target,
        ticket: u64,
        state: &Reading,
        cx: &mut Context<Self>,
    ) -> (Option<gpui::AnyElement>, Option<gpui::AnyElement>) {
        if self.reading_patch(target, ticket).is_none() {
            return (None, None);
        }
        let key = match target {
            Target::Range(id) => id as usize,
            Target::Graph => usize::MAX - 1,
            Target::File => usize::MAX,
        };
        let confirm = state.review.is_some();
        let toggle = state.result.is_some();
        let stop = state.stop.clone();
        let other = stop.clone();
        let locale = self.settings_menu_locale;
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .flex_shrink_0()
            .text_xs();
        if !state.pending {
            let title = if confirm {
                "Send diff"
            } else if state.show {
                "Original diff"
            } else if toggle {
                "Reading diff"
            } else {
                "AI Reading Diff"
            };
            bar = bar.child(
                native_components::action_button(
                    ("reading-start", key),
                    tr(locale, title),
                    confirm,
                    false,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    let Some(t) = view
                        .reading_state(target, ticket)
                        .filter(|s| Arc::ptr_eq(&stop, &s.stop))
                    else {
                        return;
                    };
                    if toggle {
                        t.show = !t.show;
                        cx.notify();
                    } else {
                        view.run_reading(target, ticket, confirm, cx);
                    }
                })),
            );
        }
        if state.pending || confirm || toggle {
            bar = bar.child(
                native_components::action_button(
                    ("reading-dismiss", key),
                    tr(locale, if toggle { "Clear" } else { "Cancel" }),
                    false,
                    false,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(t) = view
                        .reading_state(target, ticket)
                        .filter(|s| Arc::ptr_eq(&other, &s.stop))
                    {
                        *t = Reading::default();
                        cx.notify();
                    }
                })),
            );
        }
        let message = if let Some((_, s)) = &state.review {
            format!(
                "{} → {} / {}",
                tr(locale, "Selected file diff"),
                s.effective_operation_agent(ReadingDiff),
                s.effective_operation_model(ReadingDiff)
                    .unwrap_or("default")
            )
        } else if state.pending {
            tr(locale, "Loading...")
        } else if let Some((summary, _)) = &state.result {
            summary.clone()
        } else {
            state.failure.clone().unwrap_or_default()
        };
        bar = bar.child(
            div()
                .id(("reading-summary", key))
                .flex_1()
                .min_w_0()
                .max_h(px(82.))
                .overflow_y_scroll()
                .child(message),
        );
        let body = state
            .result
            .as_ref()
            .filter(|_| state.show)
            .map(|(_, rows)| {
                let rows = rows.clone();
                gpui::uniform_list(
                    ("reading-lines", key),
                    rows.len(),
                    cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                        range
                            .filter_map(|i| rows.get(i))
                            .map(|line| {
                                div()
                                    .h(px(21.))
                                    .px_2()
                                    .font_family("JetBrains Mono")
                                    .text_xs()
                                    .whitespace_nowrap()
                                    .text_color(rgb(native_action_dialog_ui::git_patch_line_color(
                                        line,
                                    )))
                                    .child(line.clone())
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1()
                .min_h_0()
                .w_full()
                .into_any_element()
            });
        (Some(bar.into_any_element()), body)
    }
}
