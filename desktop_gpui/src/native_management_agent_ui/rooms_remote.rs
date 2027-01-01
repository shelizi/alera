//! Remote projects, worktree choices and dispatch for the group chat.
use super::{rooms_recipient::room_project_trigger, *};
use alera_gpui_desktop::management_rooms::RoomMessage;
use alera_gpui_desktop::management_rooms::RoomTarget;
use alera_gpui_desktop::management_remote_work::{
    remote_attachment_problem, remote_project_matches, split_remote_room_id, RemoteHost,
    RemoteProject, RemoteRoomStart,
};
use std::time::Duration;

const REMOTE_REFRESH: Duration = Duration::from_secs(30);
const REMOTE_POLL: Duration = Duration::from_millis(1200);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RemoteSelection {
    pub runtime_id: String,
    pub host_name: String,
    pub room_id: String,
    pub project_id: String,
    pub project_name: String,
    pub workspace_id: Option<String>,
    pub profile_id: Option<String>,
}

impl RemoteSelection {
    fn for_project(host: &RemoteHost, project: &RemoteProject) -> Self {
        Self {
            runtime_id: host.runtime_id.clone(),
            host_name: host.name.clone(),
            room_id: host.room(project),
            project_id: project.id.clone(),
            project_name: project.name.clone(),
            workspace_id: (project.worktrees.len() == 1).then(|| project.worktrees[0].id.clone()),
            profile_id: (host.profiles.len() == 1).then(|| host.profiles[0].id.clone()),
        }
    }

    fn start(&self) -> Option<RemoteRoomStart> {
        Some(RemoteRoomStart {
            runtime_id: self.runtime_id.clone(),
            project_id: self.project_id.clone(),
            workspace_id: self.workspace_id.clone()?,
            profile_id: self.profile_id.clone()?,
        })
    }
}

#[derive(Default)]
pub(super) struct RemoteChoices {
    pub hosts: Vec<RemoteHost>,
    pub selected: Option<RemoteSelection>,
    pub loading: bool,
    pub problem: Option<String>,
    pub query_active: bool,
    last_refresh: Option<Instant>,
    last_poll: Option<Instant>,
}

impl RemoteChoices {
    fn pending(&self) -> bool {
        self.problem.is_none()
            && (self.hosts.is_empty()
                || self
                    .hosts
                    .iter()
                    .any(|host| matches!(host.state.as_str(), "unknown" | "looking")))
    }

    pub(super) fn host(&self, runtime_id: &str) -> Option<&RemoteHost> {
        self.hosts.iter().find(|host| host.runtime_id == runtime_id)
    }
}

const WRITING_ALREADY: &str = "Send or clear what you are writing first.";
const NOT_OFFERED_NOW: &str = "The other computer does not offer this project any more.";

impl rooms::NativeRooms {
    /// What was chosen for another computer goes with the choice of it.
    pub(super) fn forget_remote_choice(&mut self) {
        if self.remote.selected.is_some() {
            self.worker.choice = Default::default();
            self.worker.menu = false;
        }
    }
}

impl NativeManagementPanel {
    /// Starts looking only while the user is writing a project reference and
    /// the Host has confirmed that other computers exist.
    pub(super) fn watch_remote_project_completion(
        &mut self,
        text: &str,
        caret: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let hosts = self
            .rooms
            .state
            .as_ref()
            .map(|state| state.peers.iter().map(|peer| peer.name.as_str()).collect::<Vec<_>>())
            .unwrap_or_default();
        let active = caret.is_some_and(|caret| {
            room_project_trigger(text, caret, hosts.iter().copied()).is_some()
        });
        self.rooms.remote.query_active = active;
        if active {
            self.request_remote_projects(true, cx);
        }
    }

    /// The periodic room look also lets a completion notice a peer answer that
    /// arrived after the initial remoteProjects response.
    pub(super) fn poll_remote_project_completion(&mut self, cx: &mut Context<Self>) {
        let remote = &self.rooms.remote;
        let has_peers = self
            .rooms
            .state
            .as_ref()
            .is_some_and(|state| !state.peers.is_empty());
        if !remote.query_active
            || !has_peers
            || remote.loading
            || !remote.pending()
            || remote
                .last_poll
                .is_some_and(|at| at.elapsed() < REMOTE_POLL)
        {
            return;
        }
        self.request_remote_projects(false, cx);
    }

    fn request_remote_projects(&mut self, user_refresh: bool, cx: &mut Context<Self>) {
        let Some(state) = self.rooms.state.as_ref() else {
            return;
        };
        if state.peers.is_empty() || self.rooms.remote.loading {
            return;
        }
        let now = Instant::now();
        let refresh = user_refresh
            && self
                .rooms
                .remote
                .last_refresh
                .is_none_or(|at| at.elapsed() >= REMOTE_REFRESH);
        if !refresh
            && self
                .rooms
                .remote
                .last_poll
                .is_some_and(|at| at.elapsed() < REMOTE_POLL)
        {
            return;
        }
        self.rooms.remote.loading = true;
        self.rooms.remote.last_poll = Some(now);
        if refresh {
            self.rooms.remote.last_refresh = Some(now);
        }
        self.rooms.remote.problem = None;
        let relay = self.relay.clone();
        let epoch = self.rooms.epoch;
        let room = self.rooms.open.clone();
        cx.spawn(async move |owner, cx| {
            let answer = cx
                .background_spawn(async move {
                    let answer = relay.request("remoteProjects", json!({"refresh":refresh}))?;
                    let hosts = answer["hosts"].as_array().ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "not remote hosts")
                    })?;
                    Ok::<_, std::io::Error>(hosts.iter().filter_map(RemoteHost::read).collect())
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.rooms.remote.loading = false;
                if panel.rooms.epoch != epoch || panel.rooms.open != room {
                    return;
                }
                match answer {
                    Ok(hosts) => {
                        panel.rooms.remote.hosts = hosts;
                        panel.rooms.remote.problem = None;
                    }
                    Err(error) => {
                        panel.rooms.remote.problem = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether to offer pairing: the Host answered and names no computer.
    pub(super) fn lacks_other_computers(&self) -> bool {
        self.rooms
            .state
            .as_ref()
            .is_some_and(|state| state.peers.is_empty())
    }

    pub(super) fn pair_computers_button(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Button {
        action(id, self.t("Pair Another Computer…"), true)
            .xsmall()
            .on_click(cx.listener(|panel, _, _, cx| {
                // The list of projects would stay over the settings.
                panel.rooms.projects.open = None;
                cx.emit(BotChatEvent::PairComputers);
                cx.notify();
            }))
    }

    pub(super) fn remote_project_offers(&self, wanted: &str) -> Vec<rooms_recipient::RoomOffer> {
        let Some(state) = self
            .rooms
            .state
            .as_ref()
            .filter(|state| !state.peers.is_empty())
        else {
            return Vec::new();
        };
        if self.rooms.remote.hosts.is_empty() {
            return state
                .peers
                .iter()
                .filter(|peer| remote_project_matches(wanted, &peer.name, ""))
                .map(|peer| rooms_recipient::RoomOffer {
                    target: RoomTarget {
                        bot: false,
                        id: format!("peer:{}:", peer.runtime_id),
                        name: peer.name.clone(),
                    },
                    detail: self.t("Checking..."),
                    starts: false,
                    project: true,
                    insert: None,
                    join: None,
                })
                .collect();
        }
        let mut found = Vec::new();
        let peers = &state.peers;
        for host in self
            .rooms
            .remote
            .hosts
            .iter()
            .filter(|host| peers.iter().any(|peer| peer.runtime_id == host.runtime_id))
        {
            if host.projects.is_empty() && remote_project_matches(wanted, &host.name, "") {
                found.push(rooms_recipient::RoomOffer {
                    target: RoomTarget {
                        bot: false,
                        id: format!("peer:{}:", host.runtime_id),
                        name: host.name.clone(),
                    },
                    detail: self
                        .remote_problem_for(&format!("peer:{}:", host.runtime_id))
                        .map(|reason| self.t(&reason))
                        .unwrap_or_else(|| self.t("It offers no project to this computer.")),
                    starts: false,
                    project: true,
                    insert: None,
                    join: None,
                });
            }
            for project in &host.projects {
                if !remote_project_matches(wanted, &host.name, &project.name) {
                    continue;
                }
                found.push(rooms_recipient::RoomOffer {
                    target: RoomTarget {
                        bot: false,
                        id: host.room(project),
                        name: format!("{} / {}", host.name, project.name),
                    },
                    detail: self
                        .remote_problem_for(&host.room(project))
                        .map(|reason| self.t(&reason))
                        .unwrap_or_default(),
                    starts: false,
                    project: true,
                    insert: None,
                    join: None,
                });
            }
            if host.more_projects {
                found.push(rooms_recipient::RoomOffer {
                    target: RoomTarget {
                        bot: false,
                        id: format!("peer:{}:", host.runtime_id),
                        name: host.name.clone(),
                    },
                    detail: self.t("It has more than 500 projects. The rest are not listed and cannot be chosen here."),
                    starts: false,
                    project: true,
                    insert: None,
                    join: None,
                });
            }
        }
        found
    }

    pub(super) fn remote_problem_for(&self, room_id: &str) -> Option<String> {
        let (runtime_id, project_id) = split_remote_room_id(room_id).or_else(|| {
            let rest = room_id.strip_prefix("peer:")?;
            let (runtime_id, project_id) = rest.split_once(':')?;
            (project_id.is_empty()).then_some((runtime_id, project_id))
        })?;
        let peer_is_known = self
            .rooms
            .state
            .as_ref()
            .is_some_and(|state| state.peers.iter().any(|peer| peer.runtime_id == runtime_id));
        if !peer_is_known {
            return Some(self.t("The other computer is not connected."));
        }
        if let Some(problem) = &self.rooms.remote.problem {
            return Some(problem.clone());
        }
        let Some(host) = self.rooms.remote.host(runtime_id) else {
            return Some(self.t("Checking..."));
        };
        if let Some(problem) = &host.problem {
            return Some(problem.clone());
        }
        if host.state != "ready" {
            return Some(if matches!(host.state.as_str(), "unknown" | "looking") {
                self.t("Checking...")
            } else {
                self.t("The other computer is not connected.")
            });
        }
        if project_id.is_empty() {
            return Some(self.t("It offers no project to this computer."));
        }
        let Some(project) = host.project(project_id) else {
            return Some(self.t("It offers no project to this computer."));
        };
        if project.worktrees.is_empty() || host.profiles.is_empty() {
            return Some(self.t("It offers no project to this computer."));
        }
        None
    }

    pub(super) fn select_remote_project(&self, room_id: &str) -> Option<RemoteSelection> {
        let (runtime_id, project_id) = split_remote_room_id(room_id)?;
        let host = self.rooms.remote.host(runtime_id)?;
        let project = host.project(project_id)?;
        self.remote_problem_for(room_id)
            .is_none()
            .then(|| RemoteSelection::for_project(host, project))
    }

    /// Puts a task another computer did not take back into the composer, so
    /// that something else can be chosen. It is sent as a new message.
    pub(super) fn send_elsewhere_again(&mut self, message: RoomMessage, cx: &mut Context<Self>) {
        let made = self.rooms.outgoing.remote_task(&message.id);
        let made = made.map(|draft| (draft.remote.clone(), draft.attachments.clone()));
        let there = self.rooms.page.workers.get(&message.id).cloned();
        let kept = made.as_ref().and_then(|(start, _)| start.clone());
        let runtime_id = kept.as_ref().map(|start| start.runtime_id.clone()).or_else(|| {
            let remote = there.as_ref().and_then(|item| item.remote.as_ref());
            remote.map(|remote| remote.runtime_id.clone())
        });
        let (Some(runtime_id), Some(draft)) = (runtime_id, self.room_draft().cloned()) else {
            return;
        };
        if !draft.read(cx).query().trim().is_empty() || !self.rooms.files.is_empty() {
            self.rooms.error = Some(WRITING_ALREADY);
            return cx.notify();
        }
        let host = self.rooms.remote.host(&runtime_id);
        let project = host.and_then(|host| {
            let mut projects = host.projects.iter();
            let project = projects.find(|project| host.room(project) == message.project_id)?;
            Some((host, project))
        });
        let Some((host, project)) = project else {
            // Asked now, so that the next press finds it.
            self.request_remote_projects(true, cx);
            self.rooms.error = Some(NOT_OFFERED_NOW);
            return cx.notify();
        };
        let mut selected = RemoteSelection::for_project(host, project);
        if let Some(start) = &kept {
            selected.workspace_id = Some(start.workspace_id.clone());
            selected.profile_id = Some(start.profile_id.clone());
        } else if let Some(item) = &there {
            let mut trees = project.worktrees.iter();
            if let Some(tree) = trees.find(|tree| tree.name == item.workspace_name) {
                selected.workspace_id = Some(tree.id.clone());
            }
            let mut agents = host.profiles.iter();
            if let Some(agent) = agents.find(|agent| agent.name == item.profile_name) {
                selected.profile_id = Some(agent.id.clone());
            }
        }
        self.clear_recipient();
        self.rooms.about = Some(selected.room_id.clone());
        self.rooms.remote.selected = Some(selected);
        let files = made.map_or(message.attachments, |(_, files)| files);
        self.rooms.files.ready.splice(0..0, files);
        let text = message.text;
        draft.update(cx, |input, cx| input.set_query(&text, cx));
        self.rooms.error = None;
        self.rooms.focus = true;
        cx.notify();
    }

    pub(super) fn remote_start_problem(&self) -> Option<String> {
        let selected = self.rooms.remote.selected.as_ref()?;
        let Some(host) = self.rooms.remote.host(&selected.runtime_id) else {
            return Some(self.t("The other computer is not connected."));
        };
        if let Some(problem) = self.remote_problem_for(&selected.room_id) {
            return Some(problem);
        }
        let Some(project) = host.project(&selected.project_id) else {
            return Some(self.t("It offers no project to this computer."));
        };
        if let Some(problem) =
            remote_attachment_problem(host.supports_attachments, !self.rooms.files.is_empty())
        {
            return Some(self.t(problem));
        }
        if selected
            .workspace_id
            .as_ref()
            .is_none_or(|id| project.worktrees.iter().all(|worktree| worktree.id != *id))
        {
            return Some(self.t("Choose a Worktree"));
        }
        if selected
            .profile_id
            .as_ref()
            .is_none_or(|id| host.profiles.iter().all(|profile| profile.id != *id))
        {
            return Some(self.t("Choose an Agent"));
        }
        None
    }

    pub(super) fn remote_start(&self) -> Option<RemoteRoomStart> {
        if self.remote_start_problem().is_some() {
            return None;
        }
        self.rooms.remote.selected.as_ref()?.start()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_chat_project_completion_only_keeps_known_host_words_together() {
        let query = "#studio web";
        assert_eq!(
            room_project_trigger(query, query.len(), ["Studio Mac"].iter().copied()),
            Some((query, "studio web"))
        );
        let host = "#studio/";
        assert_eq!(
            room_project_trigger(host, host.len(), ["Studio Mac"].iter().copied()),
            Some((host, "studio/"))
        );
        for other in [
            "# Plan",
            "#123 followed by a full sentence",
            "#studio project\ncontinued text",
            "#studio\r\ncontinued text",
        ] {
            assert_eq!(
                room_project_trigger(other, other.len(), ["Studio Mac"].iter().copied()),
                None,
                "{other}"
            );
        }
    }

    #[test]
    fn remote_selection_defaults_single_worktree_and_agent() {
        let host = RemoteHost {
            runtime_id: "studio".into(),
            name: "Studio".into(),
            profiles: vec![alera_gpui_desktop::management_remote_work::RemoteProfile {
                id: "codex".into(),
                name: "Codex".into(),
                agent_type: "codex".into(),
            }],
            ..Default::default()
        };
        let project = RemoteProject {
            id: "app".into(),
            name: "Website".into(),
            worktrees: vec![alera_gpui_desktop::management_remote_work::RemoteWorktree {
                id: "main".into(),
                name: "main".into(),
            }],
        };
        let selected = RemoteSelection::for_project(&host, &project);
        assert_eq!(selected.room_id, "peer:studio:app");
        assert_eq!(selected.workspace_id.as_deref(), Some("main"));
        assert_eq!(selected.profile_id.as_deref(), Some("codex"));
        let mut many_hosts = host.clone();
        let another_profile = many_hosts.profiles[0].clone();
        many_hosts.profiles.push(another_profile);
        let mut many_worktrees = project.clone();
        let another_worktree = many_worktrees.worktrees[0].clone();
        many_worktrees.worktrees.push(another_worktree);
        let many = RemoteSelection::for_project(&many_hosts, &many_worktrees);
        assert!(many.workspace_id.is_none() && many.profile_id.is_none());
    }

    #[test]
    fn remote_selection_requires_both_a_worktree_and_agent() {
        let mut selected = RemoteSelection {
            runtime_id: "studio".into(),
            host_name: "Studio".into(),
            room_id: "peer:studio:app".into(),
            project_id: "app".into(),
            project_name: "Website".into(),
            ..Default::default()
        };
        assert!(selected.start().is_none());
        selected.workspace_id = Some("main".into());
        assert!(selected.start().is_none());
        selected.profile_id = Some("codex".into());
        let start = selected.start().unwrap();
        assert_eq!(start.runtime_id, "studio");
        assert_eq!(start.workspace_id, "main");
        assert_eq!(start.profile_id, "codex");
    }
}
