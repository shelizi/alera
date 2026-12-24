//! What surrounds the text: the task list of the Agent and how full its
//! context is.
use super::{chat_sending::turn_active, *};
use alera_gpui_desktop::visual_tokens::AGENT_WORKING;

struct Task {
    text: String,
    status: String,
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

fn thousands(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}k", (count + 500) / 1_000),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

/// How full the context is in percent, and how to say it.
fn context_use(locale: UiLocale, usage: &Value) -> Option<(f32, String)> {
    let used = usage["used"].as_u64()?;
    let size = usage["size"].as_u64().filter(|size| *size > 0)?;
    let percent = (used as f64 * 100. / size as f64).min(100.);
    let mut text = chat_template(
        locale,
        "Context {percent}% used, {used} of {size} tokens",
        "percent",
        &format!("{percent:.0}"),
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
        let (percent, text) = context_use(self.locale, &self.view["live"]["usage"])?;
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
        let open = local.chat.tasks_open;
        let label = chat_template(
            self.locale,
            "Tasks {progress}",
            "progress",
            &format!("{}/{}", tasks.done, tasks.items.len()),
        );
        let current = tasks.current().map(|task| task.text.clone());
        let mut tray = div()
            .flex()
            .flex_col()
            .rounded_lg()
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(TOOLBAR))
            .text_xs()
            .child(
                div()
                    .id("management-tasks")
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .min_h(px(30.))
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
                    .on_click(cx.listener(|panel, _, _, cx| {
                        let id = panel.selected.clone();
                        if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                            local.chat.tasks_open = !local.chat.tasks_open;
                        }
                        cx.notify();
                    })),
            );
        if open {
            let rows = tasks.items.iter().map(|task| {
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
                            .text_color(rgb(text))
                            .child(task.text.clone()),
                    )
            });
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
        (45., "Context 45% used, 90k of 200k tokens")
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
