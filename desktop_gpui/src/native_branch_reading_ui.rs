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
pub(super) struct Reading {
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
                "codex" | "claude" | "pi"
            )
        {
            return Err(std::io::Error::other(
                "Enable AI Assist and select Codex, Claude or Pi for Reading Diff",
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
impl Workbench {
    fn run_reading(&mut self, instance: u64, ticket: u64, confirm: bool, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let Some(tab) = self
            .git_branch_range_tabs
            .iter_mut()
            .find(|t| t.instance == instance && t.file_request == ticket && !t.file_loading)
        else {
            return;
        };
        let Some(raw) = tab.text.as_deref().and_then(branch_patch) else {
            return;
        };
        if tab.reading.pending || confirm != tab.reading.review.is_some() {
            return;
        }
        let review = tab.reading.review.take();
        let source = if confirm {
            raw.to_owned()
        } else {
            String::new()
        };
        tab.reading = Reading::default();
        tab.reading.pending = true;
        let stop = tab.reading.stop.clone();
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
                let Some(tab) = view.git_branch_range_tabs.iter_mut().find(|t| {
                    t.instance == instance
                        && t.file_request == ticket
                        && Arc::ptr_eq(&t.reading.stop, &stop)
                }) else {
                    return;
                };
                tab.reading.pending = false;
                match result {
                    Ok(Output::Review(b, s)) => tab.reading.review = Some((b, s)),
                    Ok(Output::Done(summary, lines)) => {
                        tab.reading.result = Some((summary, lines));
                        tab.reading.show = true;
                    }
                    Err(e) => tab.reading.failure = Some(e.to_string()),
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
        if tab.file_loading || tab.text.as_deref().and_then(branch_patch).is_none() {
            return (None, None);
        }
        let instance = tab.instance;
        let ticket = tab.file_request;
        let key = instance as usize;
        let state = &tab.reading;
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
            bar =
                bar.child(
                    native_components::action_button(
                        ("reading-start", key),
                        tr(locale, title),
                        confirm,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let Some(t) = view.git_branch_range_tabs.iter_mut().find(|t| {
                            t.instance == instance && Arc::ptr_eq(&stop, &t.reading.stop)
                        }) else {
                            return;
                        };
                        if toggle {
                            t.reading.show = !t.reading.show;
                            cx.notify();
                        } else {
                            view.run_reading(instance, ticket, confirm, cx);
                        }
                    })),
                );
        }
        if state.pending || confirm || toggle {
            bar =
                bar.child(
                    native_components::action_button(
                        ("reading-dismiss", key),
                        tr(locale, if toggle { "Clear" } else { "Cancel" }),
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(t) = view.git_branch_range_tabs.iter_mut().find(|t| {
                            t.instance == instance && Arc::ptr_eq(&other, &t.reading.stop)
                        }) {
                            t.reading = Reading::default();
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
