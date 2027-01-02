//! What surrounds the text: the task list of the Agent and how full its
//! context is.
use super::{chat_sending::turn_active, *};
use alera_gpui_desktop::{management_rooms::LeadTodo, visual_tokens::AGENT_WORKING};

struct RoomTodoDisclosure {
    expanded: bool,
    can_expand: bool,
    label: String,
}

struct Task {
    text: String,
    status: String,
}

impl From<&LeadTodo> for Task {
    fn from(todo: &LeadTodo) -> Self {
        Self {
            text: todo.title.clone(),
            status: todo.tray_status().to_owned(),
        }
    }
}

struct Tasks {
    items: Vec<Task>,
    done: usize,
}

impl Tasks {
    /// Nothing to show without a plan, or once everything in it is done.
    fn from_plan(plan: &Value, active: bool) -> Option<Self> {
        let items = plan
            .as_array()?
            .iter()
            .map(|item| Task {
                text: field(item, "content"),
                status: field(item, "status"),
            })
            .collect::<Vec<_>>();
        let done = items
            .iter()
            .filter(|task| task.status == "completed")
            .count();
        (!items.is_empty() && (active || done < items.len())).then_some(Self { items, done })
    }
    fn current(&self) -> Option<&Task> {
        let find = |status: &str| self.items.iter().find(|task| task.status == status);
        find("in_progress").or_else(|| find("pending"))
    }
}

pub(super) fn thousands(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}k", (count + 500) / 1_000),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

/// The title of a todo shares one line of this height with its sign and its
/// buttons, so that opened details do not move them.
const TODO_LINE: f32 = 30.;

/// The last argument of `icon_button` highlights a button, it does not disable
/// it, and the color of its icon stays when it is disabled.
fn todo_button(
    id: gpui::SharedString,
    kind: UiIcon,
    label: String,
    disabled: bool,
) -> gpui_kit::component::button::Button {
    icon_button(id, kind, label, false)
        .disabled(disabled)
        .when(disabled, |button| button.opacity(0.4))
}

/// How full the context is in percent, and how to say what is left.
fn context_use(locale: UiLocale, usage: &Value) -> Option<(f32, String)> {
    let used = usage["used"].as_u64()?;
    let size = usage["size"].as_u64().filter(|size| *size > 0)?;
    let percent = (used as f64 * 100. / size as f64).min(100.);
    let mut text = chat_template(
        locale,
        "{percent}% of the context left, {used} of {size} tokens used",
        "percent",
        &format!("{:.0}", 100. - percent.round()),
    )
    .replace("{used}", &thousands(used))
    .replace("{size}", &thousands(size));
    if let (Some(amount), Some(currency)) = (
        usage["cost"]["amount"].as_f64(),
        usage["cost"]["currency"].as_str(),
    ) {
        let cost = chat_template(
            locale,
            "Cost {amount}",
            "amount",
            &format!("{amount:.2} {currency}"),
        );
        text = format!("{text}\n{cost}");
    }
    Some((percent as f32, text))
}

impl NativeManagementPanel {
    pub(super) fn context_ring(&self) -> Option<gpui::AnyElement> {
        self.context_ring_of(&self.view["live"]["usage"])
    }

    pub(super) fn context_ring_of(&self, usage: &Value) -> Option<gpui::AnyElement> {
        let (percent, text) = context_use(self.locale, usage)?;
        let color = if percent >= 90. { AGENT_WAITING } else { MUTED };
        Some(
            div()
                .id("management-context")
                .flex_shrink_0()
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                })
                .child(
                    gpui_kit::component::progress::ProgressCircle::new("management-context-ring")
                        .value(percent)
                        .color(rgb(color))
                        .with_size(px(16.)),
                )
                .into_any_element(),
        )
    }

    pub(super) fn tasks_tray(
        &self,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let tasks = Tasks::from_plan(&self.view["live"]["plan"], turn_active(self.phase()))?;
        let label = chat_template(
            self.locale,
            "Tasks {progress}",
            "progress",
            &format!("{}/{}", tasks.done, tasks.items.len()),
        );
        let open = local.chat.tasks_open;
        let header = self.tasks_tray_header(
            "management-tasks",
            label,
            tasks.current().map(|task| task.text.clone()),
            open,
            cx.listener(|panel, _, _, cx| {
                let id = panel.selected.clone();
                if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                    local.chat.tasks_open = !local.chat.tasks_open;
                }
                cx.notify();
            }),
        );
        let mut tray = div().flex().flex_col().child(header);
        if open {
            let rows = tasks
                .items
                .iter()
                .map(|task| self.tasks_tray_row(task, None, None));
            tray = tray.child(
                div()
                    .id("management-task-list")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .px_3()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(rows.collect::<Vec<_>>()),
            );
        }
        Some(tray)
    }

    /// Where an open todo stands and how long it was not changed.
    fn room_todo_note(&self, todo: &LeadTodo) -> Option<String> {
        if todo.status == "completed" {
            return None;
        }
        let work = todo
            .wait_title
            .as_deref()
            .or(todo.wait_for_assignment_id.as_deref());
        let standing = match (todo.standing.as_deref(), work) {
            (Some("waitingWork"), _) => Some(self.tf(
                "Waiting for: {title}",
                &[("title", work.unwrap_or_default())],
            )),
            (Some("waitingUser"), _) => Some(self.t("Waiting for you")),
            (Some("inProgress"), _) => Some(self.t("In progress")),
            (Some("ready"), _) => Some(self.t("Ready to start")),
            (_, Some(title)) => {
                let key = if todo.is_waiting() {
                    "Waiting for: {title}"
                } else {
                    "Ready: {title}"
                };
                Some(self.tf(key, &[("title", title)]))
            }
            _ => None,
        };
        let age = todo.idle_minutes(chrono::Utc::now()).map(|minutes| {
            let (key, count) = match minutes {
                2880.. => ("No update for {count}d", minutes / 1440),
                60.. => ("No update for {count}h", minutes / 60),
                _ => ("No update for {count}m", minutes),
            };
            self.tf(key, &[("count", &count.to_string())])
        });
        let parts: Vec<String> = standing.into_iter().chain(age).collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    pub(super) fn room_todo_section(&self, cx: &mut Context<Self>) -> Option<(String, gpui::Div)> {
        let all = &self.rooms.state.as_ref()?.todos;
        // One that was sent is gone for the user, also before the next look.
        let todos: Vec<_> = all
            .iter()
            .filter(|todo| !matches!(self.rooms.deleting_todos.get(&todo.id), Some(None)))
            .collect();
        if todos.is_empty() {
            return None;
        }
        let items: Vec<Task> = todos.iter().map(|todo| Task::from(*todo)).collect();
        let done = items
            .iter()
            .filter(|task| task.status == "completed")
            .count();
        let tasks = Tasks { items, done };
        let label = chat_template(
            self.locale,
            "Lead Todo {progress}",
            "progress",
            &format!("{}/{}", tasks.done, tasks.items.len()),
        );
        let busy = self.rooms.busy;
        let can_control = self.room_can("todos");
        let count = todos.len();
        let rows = todos.iter().enumerate().map(|(index, todo)| {
            let deleting = self.rooms.deleting_todos.get(&todo.id);
            let subtitle = match deleting {
                Some(_) => Some(self.t("Deleted")),
                None => self.room_todo_note(todo),
            };
            // The list can leave out old completed ones, so a move names its neighbour.
            let order_at = |at: usize| todos.get(at).map_or(0, |other| other.order.max(0) as usize);
            let previous = order_at(index.saturating_sub(1));
            let next = order_at(index + 1);
            let id_up = todo.id.clone();
            let id_down = todo.id.clone();
            let id_toggle = todo.id.clone();
            let id_delete = todo.id.clone();
            let is_done = todo.status == "completed";
            let undo = deleting.map(|_| {
                let id = todo.id.clone();
                gpui_kit::component::button::Button::new(gpui::SharedString::from(format!(
                    "room-todo-undo-{}",
                    todo.id
                )))
                .label(self.t("Undo"))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.undo_delete_room_todo(&id, cx);
                }))
                .into_any_element()
            });
            let controls = can_control.then(|| {
                if let Some(undo) = undo {
                    return undo;
                }
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .child(
                        todo_button(
                            gpui::SharedString::from(format!("room-todo-up-{}", todo.id)),
                            UiIcon::ArrowUp,
                            self.t("Move Up"),
                            busy || index == 0,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.move_room_todo(id_up.clone(), previous, cx);
                        })),
                    )
                    .child(
                        todo_button(
                            gpui::SharedString::from(format!("room-todo-down-{}", todo.id)),
                            UiIcon::ArrowDown,
                            self.t("Move Down"),
                            busy || index + 1 >= count,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.move_room_todo(id_down.clone(), next, cx);
                        })),
                    )
                    .child(
                        todo_button(
                            gpui::SharedString::from(format!("room-todo-toggle-{}", todo.id)),
                            if is_done {
                                UiIcon::History
                            } else {
                                UiIcon::Check
                            },
                            self.t(if is_done {
                                "Mark as Pending"
                            } else {
                                "Mark as Done"
                            }),
                            busy,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.toggle_room_todo(id_toggle.clone(), !is_done, cx);
                        })),
                    )
                    .child(
                        todo_button(
                            gpui::SharedString::from(format!("room-todo-delete-{}", todo.id)),
                            UiIcon::Delete,
                            self.t("Delete Todo"),
                            busy,
                        )
                        // Kept apart, so a slip does not delete.
                        .ml(px(8.))
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.delete_room_todo(id_delete.clone(), cx);
                        })),
                    )
                    .children(
                        todo.keep_open_on_acceptance
                            .filter(|_| todo.assignment_id.is_some())
                            .map(|enabled| {
                                let id = todo.id.clone();
                                todo_button(
                                    gpui::SharedString::from(format!("room-todo-keep-open-{id}")),
                                    if enabled {
                                        UiIcon::Check
                                    } else {
                                        UiIcon::TaskOpen
                                    },
                                    self.t("Keep Open on Acceptance"),
                                    busy,
                                )
                                .on_click(cx.listener(
                                    move |panel, _, _, cx| {
                                        panel.keep_room_todo_open(id.clone(), !enabled, cx);
                                    },
                                ))
                            }),
                    )
                    .into_any_element()
            });
            let expanded = self.rooms.expanded_todo.as_deref() == Some(todo.id.as_str());
            let can_expand = !todo.details.trim().is_empty() || subtitle.is_some();
            let disclosure_label = self.tf(
                if expanded {
                    "Hide details for {title}"
                } else {
                    "Show details for {title}"
                },
                &[("title", todo.title.as_str())],
            );
            let id_details = todo.id.clone();
            let toggle_details = cx.listener(move |panel, _, _, cx| {
                panel.rooms.toggle_todo_details(id_details.clone());
                cx.notify();
            });
            self.room_todo_tray_row(
                todo,
                subtitle,
                controls,
                RoomTodoDisclosure {
                    expanded,
                    can_expand,
                    label: disclosure_label,
                },
                toggle_details,
            )
        });
        Some((
            label,
            // Its edge lines up with the rows above, and the color of the card
            // shows through as in Classic.
            div()
                .mx(px(6.))
                .mb_1()
                .min_w_0()
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(BORDER_ACTIVE))
                .bg(gpui::rgba((ELEVATED << 8) | 0x73))
                .overflow_hidden()
                .text_xs()
                .child(
                    div()
                        .id("management-room-todo-list")
                        .px_2()
                        .py_0p5()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(rows.collect::<Vec<_>>()),
                ),
        ))
    }

    fn tasks_tray_header(
        &self,
        id: &'static str,
        label: String,
        current: Option<String>,
        open: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(32.))
            .cursor_pointer()
            .child(icon(UiIcon::Tasks, 14., MUTED).flex_shrink_0())
            .child(div().flex_shrink_0().child(label))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .children(current.filter(|_| !open)),
            )
            .child(
                icon(
                    if open {
                        UiIcon::ChevronDown
                    } else {
                        UiIcon::ChevronUp
                    },
                    14.,
                    MUTED,
                )
                .flex_shrink_0(),
            )
            .on_click(on_click)
    }

    fn tasks_tray_row(
        &self,
        task: &Task,
        subtitle: Option<String>,
        trailing: Option<gpui::AnyElement>,
    ) -> gpui::Div {
        let (kind, color, text) = match task.status.as_str() {
            "completed" => (UiIcon::Check, MUTED, MUTED),
            "in_progress" => (UiIcon::TaskCurrent, AGENT_WORKING, TEXT),
            _ => (UiIcon::TaskOpen, MUTED, TEXT),
        };
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(icon(kind, 14., color).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_color(rgb(text)).child(task.text.clone()))
                    .children(
                        subtitle.map(|line| div().text_xs().text_color(rgb(MUTED)).child(line)),
                    ),
            )
            .children(trailing)
    }

    fn room_todo_tray_row(
        &self,
        todo: &LeadTodo,
        subtitle: Option<String>,
        trailing: Option<gpui::AnyElement>,
        disclosure: RoomTodoDisclosure,
        on_toggle: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> gpui::Div {
        let (kind, color, text) = match todo.tray_status() {
            "completed" => (UiIcon::Check, MUTED, MUTED),
            "in_progress" => (UiIcon::TaskCurrent, AGENT_WORKING, TEXT),
            _ => (UiIcon::TaskOpen, MUTED, TEXT),
        };
        let title = div()
            .flex()
            .h(px(TODO_LINE))
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(text))
                    .child(todo.title.clone()),
            )
            .children(disclosure.can_expand.then(|| {
                icon(
                    if disclosure.expanded {
                        UiIcon::ChevronDown
                    } else {
                        UiIcon::ChevronRight
                    },
                    14.,
                    MUTED,
                )
                .flex_shrink_0()
            }));
        let title = if disclosure.can_expand {
            let tooltip_label = disclosure.label.clone();
            title
                .id(gpui::SharedString::from(format!(
                    "room-todo-title-{}",
                    todo.id
                )))
                .cursor_pointer()
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip_label.clone())
                        .build(window, cx)
                })
                .on_click(on_toggle)
                .into_any_element()
        } else {
            title.into_any_element()
        };
        let mut text = div().flex().flex_col().gap_1().child(title);
        if disclosure.expanded && !todo.details.trim().is_empty() {
            text = text
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Details")),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(todo.details.clone()),
                );
        }
        text = text.children(subtitle.map(|line| {
            div()
                .min_w_0()
                .text_xs()
                .text_color(rgb(MUTED))
                .when(!disclosure.expanded, |line| line.truncate())
                .child(line)
        }));
        let state = self.t(match todo.tray_status() {
            "completed" => "Completed",
            "in_progress" => "In Progress",
            _ => "Not Started",
        });
        let sign = div()
            .id(gpui::SharedString::from(format!(
                "room-todo-state-{}",
                todo.id
            )))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(state.clone()).build(window, cx)
            })
            .flex()
            .flex_shrink_0()
            .h(px(TODO_LINE))
            .items_center()
            .child(icon(kind, 14., color));
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(sign)
            .child(div().flex_1().min_w_0().child(text))
            .children(trailing)
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_tasks_and_context_say_what_matters() {
    let plan = |states: &[&str]| -> Value {
        states
            .iter()
            .map(|state| json!({"content":format!("do {state}"),"status":state}))
            .collect()
    };
    let mixed = Tasks::from_plan(&plan(&["completed", "pending", "in_progress"]), false).unwrap();
    assert_eq!((mixed.done, mixed.items.len()), (1, 3));
    assert_eq!(mixed.current().unwrap().text, "do in_progress");
    let done = plan(&["completed"]);
    assert!(Tasks::from_plan(&done, true).is_some());
    assert!(Tasks::from_plan(&done, false).is_none());
    assert!(Tasks::from_plan(&json!([]), true).is_none());
    assert!(Tasks::from_plan(&Value::Null, true).is_none());

    let mut usage = json!({"used":90_000,"size":200_000});
    let (percent, text) = context_use(UiLocale::English, &usage).unwrap();
    assert_eq!(
        (percent, text.as_str()),
        (45., "55% of the context left, 90k of 200k tokens used")
    );
    usage["cost"] = json!({"amount":0.421,"currency":"USD"});
    let (_, text) = context_use(UiLocale::English, &usage).unwrap();
    assert!(text.ends_with("\nCost 0.42 USD"));
    assert!(context_use(UiLocale::English, &json!({"used":1,"size":0})).is_none());
    assert!(context_use(UiLocale::English, &Value::Null).is_none());
    assert_eq!(
        (thousands(999), thousands(1_200_000)),
        ("999".into(), "1.2M".into())
    );
}

#[cfg(test)]
#[test]
fn lead_todo_tray_uses_the_title_and_keeps_details_separate() {
    let todo = LeadTodo::read(&json!({
        "id":"todo-1",
        "title":"Review result",
        "details":"Check the summary and test notes",
        "content":"Review result\nCheck the summary and test notes",
        "status":"pending"
    }))
    .unwrap();
    let task = Task::from(&todo);
    assert_eq!(task.text, "Review result");
    assert_eq!(todo.details, "Check the summary and test notes");
}
