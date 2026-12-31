//! How the dialog of "Files Changed" looks.
use super::*;

impl RemoteResultsView {
    fn t(&self, source: &str) -> String {
        management_tr(self.locale, source)
    }

    fn button(
        &self,
        id: String,
        label: &'static str,
        icon: UiIcon,
    ) -> gpui_kit::component::button::Button {
        localized_action(self.locale, gpui::SharedString::from(id), label, true)
            .xsmall()
            .icon(menu_icon(icon))
    }

    fn note(&self, text: String, color: u32) -> Div {
        div().text_xs().text_color(rgb(color)).child(text)
    }

    fn sentence(&self, words: &Words) -> String {
        management_template(self.locale, &words.text, &[("name", &self.computer)])
    }

    /// Why something did not work, with what can be done about it.
    fn failure(
        &self,
        key: String,
        words: &Words,
        retry: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = match words.step {
            NextStep::Retry => Some(
                self.button(key, "Retry", UiIcon::Refresh)
                    .on_click(cx.listener(move |view, _, _, cx| retry(view, cx))),
            ),
            NextStep::Refresh => Some(
                self.button(key, "Refresh", UiIcon::Refresh)
                    .on_click(cx.listener(|view, _, _, cx| view.load(cx))),
            ),
            NextStep::None => None,
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.note(self.sentence(words), AGENT_BLOCKED))
            .children(button)
    }

    fn progress(&self, copy: &ResultCopy) -> Div {
        let percent = percent(copy);
        let label = management_template(
            self.locale,
            "Getting File ({percent}%)",
            &[("percent", &percent.to_string())],
        );
        let done = div()
            .h_full()
            .rounded_full()
            .bg(rgb(AGENT_WORKING))
            .w(gpui::relative(percent as f32 / 100.));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.note(label, MUTED))
            .child(
                div()
                    .h(px(3.))
                    .w_full()
                    .rounded_full()
                    .bg(rgb(BORDER_ACTIVE))
                    .child(done),
            )
    }

    fn received(&self, file: &ResultFile, cx: &mut Context<Self>) -> Div {
        let path = file.copy.path.clone().map(PathBuf::from);
        let runs_here = path.as_deref().is_some_and(runs);
        let offers = offered(file, &file.copy, runs_here);
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.note(self.t("Received"), MUTED));
        let Some(path) = path else {
            return row;
        };
        if offers.open {
            let (path, name) = (path.clone(), file.name.clone());
            let button = self.button(format!("result-open-{}", file.id), "Open", UiIcon::External);
            row = row.child(button.on_click(cx.listener(move |view, _, window, cx| {
                let link = ChatFileLink {
                    name: name.clone(),
                    path: Some(path.clone()),
                    picture: None,
                    spot: None,
                };
                // The file opens below the dialog, which is in the way then.
                window.close_dialog(cx);
                let _ = view
                    .owner
                    .update(cx, |_, cx| cx.emit(BotChatEvent::OpenFile(link)));
            })));
        }
        if offers.show_in_folder {
            let key = format!("result-reveal-{}", file.id);
            let button = self.button(key, "Show in Folder", UiIcon::FolderOpen);
            row = row.child(button.on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path))));
        }
        row
    }

    /// The copy of one file, or how to get it.
    fn copy(&self, file: &ResultFile, cx: &mut Context<Self>) -> Div {
        let id = file.id.clone();
        let again = move |view: &mut Self, cx: &mut Context<Self>| view.fetch(&id, cx);
        let key = format!("result-again-{}", file.id);
        if let Some(words) = self.failures.get(&file.id) {
            return self.failure(key, words, again, cx);
        }
        match file.copy.state {
            CopyState::None => {
                let id = file.id.clone();
                let key = format!("result-get-{}", file.id);
                let button = self.button(key, "Get File", UiIcon::Download);
                div()
                    .flex()
                    .child(button.on_click(cx.listener(move |view, _, _, cx| view.fetch(&id, cx))))
            }
            CopyState::Fetching => self.progress(&file.copy),
            CopyState::Failed => {
                let words = copy_problem_words(file.copy.problem.as_deref());
                self.failure(key, &words, again, cx)
            }
            CopyState::Ready => self.received(file, cx),
        }
    }

    fn difference(&self, file: &ResultFile, cx: &mut Context<Self>) -> Div {
        if let Some(words) = self.diff_failures.get(&file.id) {
            let id = file.id.clone();
            let again = move |view: &mut Self, cx: &mut Context<Self>| view.load_diff(&id, cx);
            return self.failure(format!("result-diff-again-{}", file.id), words, again, cx);
        }
        let key = format!("result-diff-{}", file.id);
        match self.owner.upgrade() {
            Some(panel) => panel.read(cx).read_diff(&key, self.diffs.get(&file.id)),
            None => div(),
        }
    }

    fn row(&self, file: &ResultFile, cx: &mut Context<Self>) -> Div {
        let open = self.open.contains(&file.id);
        let folder = folder_of(&file.path, LONGEST_FOLDER);
        let counts = file.changed.then(|| {
            change_notes(&[ManagementFileChange {
                path: file.path.clone(),
                added: file.added,
                removed: file.removed,
            }])
        });
        let size = (file.size > 0).then(|| self.note(file_size(file.size), MUTED));
        let facts = div()
            .flex()
            .gap_2()
            .text_xs()
            .children(
                counts
                    .into_iter()
                    .flatten()
                    .map(|(note, color)| div().text_color(rgb(color)).child(note)),
            )
            .children(size);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(file.name.clone()))
            .when(!folder.is_empty(), |words| {
                words.child(self.note(folder, MUTED).truncate())
            })
            .child(facts);
        let id = file.id.clone();
        let head = div()
            .id(gpui::SharedString::from(format!("result-row-{}", file.id)))
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(28.))
            .rounded_md()
            .child(words)
            .when(file.diff, |head| {
                let chevron = if open {
                    UiIcon::ChevronDown
                } else {
                    UiIcon::ChevronRight
                };
                head.cursor_pointer()
                    .hover(|style| style.bg(rgb(ACTIVE)))
                    .on_click(cx.listener(move |view, _, _, cx| view.toggle(&id, cx)))
                    .child(menu_icon(chevron).text_color(rgb(MUTED)))
            });
        let below = match file.problem.as_deref() {
            Some(problem) => {
                let words =
                    alera_gpui_desktop::management_remote_results::code_words(problem, None);
                self.note(self.sentence(&words), AGENT_BLOCKED)
            }
            None => self.copy(file, cx),
        };
        let difference = open.then(|| self.difference(file, cx));
        div()
            .flex()
            .flex_col()
            .py_1()
            .child(head)
            .child(below)
            .children(difference)
    }

    fn body(&self, cx: &mut Context<Self>) -> Div {
        let body = div().flex().flex_col().gap_2().text_sm();
        if self.loading {
            return body.child(self.note(self.t("Asking the Other Computer…"), MUTED));
        }
        if let Some(words) = &self.failed {
            let button = self.button("results-try-again".into(), "Try Again", UiIcon::Refresh);
            return body.child(div().child(self.sentence(words))).child(
                div()
                    .flex()
                    .child(button.on_click(cx.listener(|view, _, _, cx| view.load(cx)))),
            );
        }
        let Some(results) = &self.results else {
            return body;
        };
        let shared = results.shared.then(|| {
            let text = self.t("This may include changes of other Agents or of the user.");
            self.note(text, MUTED)
        });
        let none = results
            .files
            .is_empty()
            .then(|| div().child(self.t("There are no files to show for this work yet.")));
        let more = (results.more > 0).then(|| {
            let text = management_template(
                self.locale,
                "{count} more files are not listed.",
                &[("count", &results.more.to_string())],
            );
            self.note(text, MUTED)
        });
        let rows: Vec<Div> = results
            .files
            .iter()
            .map(|file| self.row(file, cx))
            .collect();
        body.children(shared)
            .children(none)
            .children(rows)
            .children(more)
    }
}

impl Render for RemoteResultsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height = f32::from(window.viewport_size().height) * 0.7;
        let id = gpui::SharedString::from("results-refresh");
        let refresh = localized_action(self.locale, id, "Refresh", !self.loading)
            .xsmall()
            .icon(menu_icon(UiIcon::Refresh))
            .on_click(cx.listener(|view, _, _, cx| view.load(cx)));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().justify_end().child(refresh))
            .child(
                div()
                    .id("management-remote-results")
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .child(self.body(cx)),
            )
    }
}
