//! The worktree that is open now, beside the title of the group chat. It says
//! where the window is, not what the messages are about.
use super::*;
use alera_gpui_desktop::{runtime_catalog::RuntimeCatalog, worktree_review::place_text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OpenPlace {
    place: String,
    /// Where its name does not already tell it.
    branch: Option<String>,
}

impl OpenPlace {
    pub fn find(catalog: &RuntimeCatalog, root: &Path) -> Option<Self> {
        let open = catalog.workspaces.iter().find(|one| one.path == root)?;
        let project = catalog.projects.iter().find(|one| one.id == open.project_id)?;
        Some(Self {
            place: place_text(None, &project.name, &open.name, None),
            branch: open.branch.clone().filter(|branch| *branch != open.name),
        })
    }
}

impl NativeManagementPanel {
    pub(super) fn set_open_place(&mut self, place: Option<OpenPlace>, cx: &mut Context<Self>) {
        if self.open_place != place {
            self.open_place = place;
            cx.notify();
        }
    }

    /// Only in the main work area. Elsewhere the window shows it already.
    pub(super) fn open_place_label(&self) -> Option<gpui::Stateful<gpui::Div>> {
        let open = self.open_place.as_ref().filter(|_| self.hub && !self.floating)?;
        let mut tooltip = format!("{}\n{}", tr(self.locale, "Currently open"), open.place);
        if let Some(branch) = &open.branch {
            tooltip.push_str(&format!("\n{branch}"));
        }
        Some(
            div()
                .id("management-open-place")
                .ml(px(6.))
                .min_w_0()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(icon(UiIcon::Worktree, 14., MUTED).flex_shrink_0())
                .child(div().min_w_0().truncate().child(open.place.clone()))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                }),
        )
    }
}

#[cfg(test)]
#[test]
fn management_room_title_names_the_open_worktree() {
    use alera_gpui_desktop::runtime_catalog::{RuntimeProject, RuntimeWorkspace};
    let mut catalog = RuntimeCatalog::default();
    catalog.projects.push(RuntimeProject {
        id: "p".into(),
        name: "Alera".into(),
        root: "/a".into(),
    });
    for (name, path, branch) in [("main", "/a", "main"), ("feature", "/b", "feat/a")] {
        catalog.workspaces.push(RuntimeWorkspace {
            id: name.into(),
            project_id: "p".into(),
            name: name.into(),
            path: path.into(),
            branch: Some(branch.into()),
            is_pinned: false,
            tag_names: Vec::new(),
            tag_ids: Vec::new(),
            section_id: None,
            parent_workspace_id: None,
            is_archived: false,
        });
    }
    let open = |path: &str| OpenPlace::find(&catalog, Path::new(path));
    let place = |text: &str, branch: Option<&str>| {
        Some(OpenPlace { place: text.into(), branch: branch.map(str::to_owned) })
    };
    assert_eq!(open("/a"), place("Alera › main", None));
    assert_eq!(open("/b"), place("Alera › feature", Some("feat/a")));
    assert_eq!(open("/elsewhere"), None);
}
