//! The project a message of a Bot chat is about, chosen with `#` as in the
//! group chat. It belongs to one message.
use super::{chat_completion::CompletionItem, *};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChatProject {
    pub id: String,
    pub name: String,
}

impl ChatProject {
    pub fn read(value: &Value) -> Option<Self> {
        let (id, name) = (field(value, "id"), field(value, "name"));
        (!id.is_empty() && !name.is_empty()).then_some(Self { id, name })
    }

    pub fn tag(&self) -> gpui::Div {
        project_tag(&self.name)
    }
}

/// How a message tells its project.
pub(super) fn project_tag(name: &str) -> gpui::Div {
    let label = div().max_w(px(160.)).min_w_0().truncate();
    label.text_xs().text_color(rgb(MUTED)).child(format!("# {name}"))
}

pub(super) fn matching_projects(projects: &[ChatProject], wanted: &str) -> Vec<CompletionItem> {
    let wanted = wanted.to_lowercase();
    let found = projects.iter().filter(|project| project.name.to_lowercase().contains(&wanted));
    let items = found.map(|project| CompletionItem {
        title: project.name.clone(),
        project: Some(project.clone()),
        ..Default::default()
    });
    items.collect()
}

impl NativeManagementPanel {
    /// Older Hosts would drop it without a word.
    pub(super) fn takes_project(&self) -> bool {
        self.view["live"]["takesProject"] == true
    }

    pub(super) fn set_projects(&mut self, projects: &[ChatProject], cx: &mut Context<Self>) {
        if self.projects != projects {
            self.projects = projects.to_vec();
            cx.notify();
        }
    }

    /// What the message being written is about.
    pub(super) fn message_project(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let project = self.selected_chat()?.project.as_ref()?;
        let button = action("management-chat-project", format!("# {}", project.name), true)
            .xsmall()
            .max_w(px(160.))
            .tooltip(self.t("Remove Project from Message"))
            .on_click(cx.listener(|panel, _, _, cx| {
                let id = panel.selected.clone();
                if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                    local.chat.project = None;
                }
                cx.notify();
            }));
        Some(button.into_any_element())
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_offers_projects_by_any_part_of_the_name() {
    let project = |id: &str, name: &str| ChatProject { id: id.into(), name: name.into() };
    let projects = [project("a", "Alera"), project("b", "Website"), project("c", "網站")];
    let names = |wanted: &str| {
        let items = matching_projects(&projects, wanted);
        items.into_iter().map(|item| item.project.unwrap().id).collect::<Vec<_>>()
    };
    assert_eq!(names("SITE"), ["b"]);
    assert_eq!(names("網"), ["c"]);
    assert_eq!(names("").len(), 3);
    assert_eq!(ChatProject::read(&json!({"id":"a","name":"Alera"})), Some(projects[0].clone()));
    assert_eq!(ChatProject::read(&json!({"id":"a"})), None);
}
