//! "Files Changed" of work on another computer: the list, the differences and
//! the copies on this computer.
use super::{
    tool_details::{change_notes, ToolDetail},
    *,
};
use crate::{native_chat_file_ui::ChatFileLink, native_ui_icons::menu_icon};
use alera_gpui_desktop::{
    chat_file_kind::runs,
    management_bot_work::Assignment,
    management_center::ManagementFileChange,
    management_remote_results::{
        copy_problem_words, error_words, file_size, folder_of, offered, offers_files, parse_copy,
        parse_results, percent, CopyState, NextStep, ResultCopy, ResultFile, Results, Words,
    },
    management_runtime_bridge::host_code,
};
use gpui::{Div, WeakEntity};
use std::{collections::HashSet, path::PathBuf, time::Duration};

mod rows;

/// How often a running copy is asked about.
const EVERY: Duration = Duration::from_secs(1);
const LONGEST_FOLDER: usize = 70;

/// What the dialog shows. It goes when the dialog is closed, and the questions
/// about running copies go with it.
pub(super) struct RemoteResultsView {
    owner: WeakEntity<NativeManagementPanel>,
    relay: ManagementRelay,
    locale: UiLocale,
    work: String,
    computer: String,
    loading: bool,
    failed: Option<Words>,
    results: Option<Results>,
    open: HashSet<String>,
    diffs: HashMap<String, Result<ToolDetail, ()>>,
    diff_failures: HashMap<String, Words>,
    failures: HashMap<String, Words>,
    /// Counts the lists that arrived. Answers about an earlier one are dropped,
    /// but not while the next is only asked for, which may fail.
    generation: u64,
    watching: bool,
}

/// Why a request failed, in words.
fn words_of(error: &std::io::Error) -> Words {
    error_words(host_code(error), host_reason(error))
}

impl RemoteResultsView {
    /// The other computer is connected to and reads its worktree first, so
    /// this runs beside what draws.
    fn ask(
        &self,
        method: &'static str,
        payload: Value,
        done: impl FnOnce(&mut Self, std::io::Result<Value>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (relay, generation) = (self.relay.clone(), self.generation);
        cx.spawn(async move |view, cx| {
            let answer = cx
                .background_spawn(async move { relay.request(method, payload) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.generation == generation {
                    done(view, answer, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Also the way to see a file as it is now, which has another ID then.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.failed = None;
        let payload = json!({"assignmentId": self.work});
        self.ask(
            "remoteResults",
            payload,
            |view, answer, cx| {
                view.loading = false;
                match answer {
                    Ok(answer) => {
                        view.generation += 1;
                        view.results = Some(parse_results(&answer));
                        view.open.clear();
                        view.diffs.clear();
                        view.diff_failures.clear();
                        view.failures.clear();
                        view.watch(cx);
                    }
                    Err(error) => view.failed = Some(words_of(&error)),
                }
            },
            cx,
        );
        cx.notify();
    }

    fn file(&self, id: &str) -> Option<&ResultFile> {
        self.results
            .as_ref()?
            .files
            .iter()
            .find(|file| file.id == id)
    }

    fn set_copy(&mut self, id: &str, copy: ResultCopy) {
        let files = self
            .results
            .iter_mut()
            .flat_map(|results| &mut results.files);
        for file in files.filter(|file| file.id == id) {
            file.copy = copy.clone();
        }
    }

    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.open.remove(id) {
            self.open.insert(id.to_owned());
            if !matches!(self.diffs.get(id), Some(Ok(_))) {
                self.load_diff(id, cx);
            }
        }
        cx.notify();
    }

    fn load_diff(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(file) = self.file(id) else {
            return;
        };
        let change = ManagementFileChange {
            path: file.path.clone(),
            added: file.added,
            removed: file.removed,
        };
        self.diffs.remove(id);
        self.diff_failures.remove(id);
        let payload = json!({"assignmentId": self.work, "resultId": id});
        let id = id.to_owned();
        self.ask(
            "remoteResultDiff",
            payload,
            move |view, answer, _| match answer {
                Ok(answer) => {
                    view.diffs
                        .insert(id, Ok(ToolDetail::from_diff(change, &answer)));
                }
                Err(error) => {
                    view.diff_failures.insert(id, words_of(&error));
                }
            },
            cx,
        );
        cx.notify();
    }

    fn fetch(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(size) = self.file(id).map(|file| file.size) else {
            return;
        };
        self.failures.remove(id);
        let fetching = ResultCopy {
            state: CopyState::Fetching,
            size,
            ..Default::default()
        };
        self.set_copy(id, fetching);
        let payload = json!({"assignmentId": self.work, "resultId": id, "start": true});
        let id = id.to_owned();
        self.ask(
            "fetchRemoteResult",
            payload,
            move |view, answer, cx| {
                match answer {
                    Ok(answer) => view.set_copy(&id, parse_copy(&answer)),
                    Err(error) => {
                        view.set_copy(&id, ResultCopy::default());
                        view.failures.insert(id, words_of(&error));
                    }
                }
                view.watch(cx);
            },
            cx,
        );
        cx.notify();
    }

    fn fetching(&self) -> Vec<String> {
        let files = self.results.iter().flat_map(|results| &results.files);
        files
            .filter(|file| file.copy.state == CopyState::Fetching)
            .map(|file| file.id.clone())
            .collect()
    }

    /// Asks how far the running copies are, without starting anything.
    fn watch(&mut self, cx: &mut Context<Self>) {
        if self.watching || self.fetching().is_empty() {
            return;
        }
        self.watching = true;
        let relay = self.relay.clone();
        cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(EVERY).await;
            let asked = view.update(cx, |view, _| {
                (view.generation, view.work.clone(), view.fetching())
            });
            // The dialog is closed.
            let Ok((generation, work, files)) = asked else {
                return;
            };
            if files.is_empty() {
                let _ = view.update(cx, |view, _| view.watching = false);
                return;
            }
            for id in files {
                let relay = relay.clone();
                let payload = json!({"assignmentId": work, "resultId": id, "start": false});
                let answer = cx
                    .background_spawn(async move { relay.request("fetchRemoteResult", payload) })
                    .await;
                // The Host goes on by itself after a failure, and is asked again.
                let Ok(answer) = answer else {
                    continue;
                };
                let kept = view.update(cx, |view, cx| {
                    if view.generation == generation {
                        view.set_copy(&id, parse_copy(&answer));
                        cx.notify();
                    }
                });
                if kept.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}

impl NativeManagementPanel {
    /// Among the buttons of the newest card of work on another computer.
    pub(super) fn remote_results_button(
        &self,
        work: Option<&Assignment>,
        peeked: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::component::button::Button> {
        let work = work?;
        let remote = work.remote.as_ref()?;
        // `work` is only given for its newest card.
        if peeked || !offers_files(remote.arrived, true, self.room_can("remoteResults")) {
            return None;
        }
        let id = gpui::SharedString::from(format!("room-files-{}", work.id));
        let (work, computer) = (work.id.clone(), remote.host_name.clone());
        let button = localized_action(self.locale, id, "Files Changed", true)
            .xsmall()
            .icon(menu_icon(UiIcon::GitCompare));
        Some(button.on_click(cx.listener(move |panel, _, window, cx| {
            panel.show_remote_results(work.clone(), computer.clone(), window, cx)
        })))
    }

    fn show_remote_results(
        &mut self,
        work: String,
        computer: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let (relay, locale) = (self.relay.clone(), self.locale);
        let view = cx.new(|cx| {
            let mut view = RemoteResultsView {
                owner,
                relay,
                locale,
                work,
                computer,
                loading: false,
                failed: None,
                results: None,
                open: HashSet::new(),
                diffs: HashMap::new(),
                diff_failures: HashMap::new(),
                failures: HashMap::new(),
                generation: 0,
                watching: false,
            };
            view.load(cx);
            view
        });
        let title = self.t("Files Changed");
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(title.clone())
                .w(px(720.))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .child(view.clone())
        });
    }
}
