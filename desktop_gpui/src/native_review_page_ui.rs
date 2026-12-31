use super::*;

impl Workbench {
    /// Startup Git remote lookup is not on the window creation path: even a
    /// simple Git config query may spawn a process on Windows/Dropbox.
    /// Explicit user review actions still use their existing fresh lookup.
    pub(super) fn discover_review_url_in_background(&mut self, cx: &mut Context<Self>) {
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let found = cx.background_spawn(async move {
                alera_core::git::repository_remote_url(&root.to_string_lossy())
                    .map_err(|error| error.to_string())
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                match found {
                    Ok(Some(remote)) => {
                        view.review_browser_url = repository_pull_requests_url(&remote);
                        view.review_browser_error = if view.review_browser_url.is_none() {
                            Some("This Git remote cannot be mapped safely to a GitHub, Gitea or GitLab review URL".into())
                        } else {
                            None
                        };
                    }
                    Ok(None) => {
                        view.review_browser_url = None;
                        view.review_browser_error = Some("This workspace has no Git remote".into());
                    }
                    Err(error) => {
                        view.review_browser_url = None;
                        view.review_browser_error =
                            Some(format!("Cannot inspect Git remote: {error}"));
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Read-only review entry until Native's provider-authenticated API
    /// controller is connected. This never stores credentials or fetches a PR.
    pub(super) fn refresh_review_browser_url(&mut self) {
        let root = self.model.root().to_string_lossy().into_owned();
        match alera_core::git::repository_remote_url(&root) {
            Ok(Some(remote)) => {
                self.review_browser_url = repository_pull_requests_url(&remote);
                self.review_browser_error = if self.review_browser_url.is_none() {
                    Some("This Git remote cannot be mapped safely to a GitHub, Gitea or GitLab review URL".into())
                } else {
                    None
                };
            }
            Ok(None) => {
                self.review_browser_url = None;
                self.review_browser_error = Some("This workspace has no Git remote".into());
            }
            Err(error) => {
                self.review_browser_url = None;
                self.review_browser_error = Some(format!("Cannot inspect Git remote: {error}"));
            }
        }
    }

    pub(super) fn open_pull_requests_panel(&mut self, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::PullRequests;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        self.refresh_review_browser_url();
        self.refresh_pull_request_list(false, cx);
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    pub(super) fn open_pull_requests_in_browser(&mut self, cx: &mut Context<Self>) {
        self.refresh_review_browser_url();
        if let Some(url) = &self.review_browser_url {
            cx.open_url(url);
        } else if let Some(error) = &self.review_browser_error {
            self.model
                .set_status(format!("Cannot open Pull Requests: {error}"));
        }
        cx.notify();
    }
}
