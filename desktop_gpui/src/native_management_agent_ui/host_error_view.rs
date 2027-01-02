//! An error of the Host in the chat: what happened and what to do, with the
//! Host's own sentence under Details.
use super::*;
use alera_gpui_desktop::host_errors::host_error_words;

impl NativeManagementPanel {
    pub(super) fn host_error(&self, error: &str, cx: &Context<Self>) -> gpui::Div {
        let line = |text: String| div().px_3().text_xs().child(text);
        let Some((words, values)) = host_error_words(error) else {
            return line(self.t(error));
        };
        let open = self.error_details;
        let toggle = div()
            .id("management-error-details")
            .px_3()
            .cursor_pointer()
            .text_xs()
            .text_color(rgb(MUTED))
            .child(self.t("Details"))
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.error_details = !panel.error_details;
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .child(line(management_template(self.locale, words, &values)))
            .child(toggle)
            .when(open, |column| column.child(line(error.to_owned())))
    }
}
