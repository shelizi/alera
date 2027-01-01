//! When the uppermost message of a chat was said, beside the scrollbar while
//! the reader scrolls or holds it, and in the group chat the work it belongs
//! to. It is a view of its own, so that only the label is drawn again.
use super::*;
use alera_gpui_desktop::management_rooms::RoomMessage;
use chrono::{DateTime, Datelike, Local};
use std::time::{Duration, Instant};

const LINGER: Duration = Duration::from_secs(1);
/// Narrower than this there is only room for the time.
const TASK_MIN_WIDTH: f32 = 480.;
/// The rail and the scrollbar stand to the right of the label.
const RIGHT: f32 = 44.;

#[derive(Debug, PartialEq)]
enum When {
    Today(String),
    Yesterday(String),
    Before(String),
}

fn when(at: DateTime<Local>, now: DateTime<Local>) -> When {
    let (day, today) = (at.date_naive(), now.date_naive());
    let time = at.format("%H:%M").to_string();
    if day == today {
        When::Today(time)
    } else if Some(day) == today.pred_opt() {
        When::Yesterday(time)
    } else if day.year() == today.year() {
        When::Before(at.format("%m-%d %H:%M").to_string())
    } else {
        When::Before(at.format("%Y-%m-%d %H:%M").to_string())
    }
}

/// An estimate for small text, where a wide letter takes nearly a full em.
fn about(text: &str) -> f32 {
    text.chars()
        .map(|letter| if letter.is_ascii() { 6.5 } else { 12. })
        .sum()
}

/// The line about the work: none where the chat is narrow, and the project
/// only where it fits beside the title.
fn work_line(width: f32, task: Option<&str>, project: Option<&str>) -> Option<String> {
    let task = task.filter(|task| !task.is_empty() && width >= TASK_MIN_WIDTH)?;
    let both = project.map(|project| format!("{task} · {project}"));
    let room = (width * 0.4).min(320.);
    Some(
        both.filter(|both| about(both) <= room)
            .unwrap_or_else(|| task.to_owned()),
    )
}

pub(super) struct RoomStamp {
    owner: gpui::WeakEntity<NativeManagementPanel>,
    /// Of the conversation with a Bot, not of the group chat.
    chat: bool,
    /// Shown up to then. Only the wheel and the scrollbar set it, so neither
    /// following the end nor a jump shows anything.
    until: Option<Instant>,
    timer: Option<gpui::Task<()>>,
}

impl RoomStamp {
    pub(super) fn new(owner: gpui::WeakEntity<NativeManagementPanel>, chat: bool) -> Self {
        Self {
            owner,
            chat,
            until: None,
            timer: None,
        }
    }

    /// The reader turned the wheel.
    pub(super) fn wake(&mut self, cx: &mut Context<Self>) {
        self.until = Some(Instant::now() + LINGER);
        self.arm(LINGER, cx);
        cx.notify();
    }

    fn arm(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |stamp, cx| {
            cx.background_executor().timer(after).await;
            let _ = stamp.update(cx, |stamp, cx| {
                stamp.timer = None;
                cx.notify();
            });
        }));
    }
}

impl Render for RoomStamp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div();
        };
        let panel = owner.read(cx);
        let Some(rows) = panel.stamped_list(self.chat) else {
            return div();
        };
        let now = Instant::now();
        if rows.is_scrollbar_dragging() {
            // Who holds the scrollbar was not led anywhere anymore.
            if !self.chat {
                panel.rooms.stays.take();
            }
            self.until = Some(now + LINGER);
            self.timer = None;
        } else if let Some(left) = self
            .until
            .and_then(|until| until.checked_duration_since(now))
        {
            if self.timer.is_none() {
                self.arm(left, cx);
            }
        } else {
            self.until = None;
        }
        if self.until.is_none() {
            return div();
        }
        let panel = owner.read(cx);
        let view = rows.viewport_bounds();
        let (width, height) = (f32::from(view.size.width), f32::from(view.size.height));
        // A row without a message leaves it to the next one.
        let found = (rows.logical_scroll_top().item_ix..rows.item_count())
            .filter(|index| {
                rows.bounds_for_item(*index)
                    .is_none_or(|bounds| bounds.bottom() - view.top() > px(24.))
            })
            .find_map(|index| panel.stamp_of(self.chat, index, width));
        let Some((Some(at), line)) = found else {
            return div();
        };
        let time = match when(at, Local::now()) {
            When::Today(time) | When::Before(time) => time,
            When::Yesterday(time) => panel.tf("Yesterday {time}", &[("time", &time)]),
        };
        let tall = if line.is_some() { 40. } else { 22. };
        let most = f32::from(rows.max_offset_for_scrollbar().y);
        let done = if most > 0. {
            (-f32::from(rows.scroll_px_offset_for_scrollbar().y) / most).clamp(0., 1.)
        } else {
            1.
        };
        let thumb = (height * height / (height + most).max(1.))
            .max(48.)
            .min(height);
        let place = (thumb / 2. + done * (height - thumb) - tall / 2.)
            .min(height - tall)
            .max(0.);
        div().size_full().relative().child(
            div()
                .absolute()
                .top(px(place))
                .right(px(RIGHT))
                .max_w(px((width * 0.4).min(320.)))
                .flex()
                .flex_col()
                .items_end()
                .px_2()
                .py(px(2.))
                .rounded_md()
                .border_1()
                .border_color(rgb(BORDER))
                .bg(rgb(ELEVATED))
                .text_xs()
                .child(div().whitespace_nowrap().child(time))
                .children(line.map(|line| {
                    div()
                        .max_w_full()
                        .truncate()
                        .text_color(rgb(MUTED))
                        .child(line)
                })),
        )
    }
}

/// When a message was said, if that is known, and the line about its work.
type Stamp = (Option<DateTime<Local>>, Option<String>);

impl NativeManagementPanel {
    /// The list of the shown chat.
    fn stamped_list(&self, chat: bool) -> Option<gpui::ListState> {
        if !chat {
            return Some(self.rooms.rows.clone());
        }
        let local = self.local.get(self.selected.as_ref()?)?;
        Some(local.history_list.clone())
    }

    /// None for a row of the list that shows no message.
    fn stamp_of(&self, chat: bool, row: usize, width: f32) -> Option<Stamp> {
        if !chat {
            let message = self.rooms.page.messages.get(row)?;
            let at = message.created_at.as_deref();
            let at = at.and_then(|at| DateTime::parse_from_rfc3339(at).ok());
            let at = at.map(|at| at.with_timezone(&Local));
            return Some((at, self.stamp_work(message, width)));
        }
        let local = self.local.get(self.selected.as_ref()?)?;
        // The first row of the list is its header.
        let shown = local.chat.rows.get(row.checked_sub(1)?)?;
        let said = self.messages.get(shown.range.clone())?.iter();
        let mut said = said.filter(|message| {
            matches!(
                message.kind,
                "You" | "Notice" | "Agent" | "Thought" | "Tool"
            )
        });
        let message = said.next()?;
        let at = message.at.and_then(DateTime::from_timestamp_millis);
        Some((at.map(|at| at.with_timezone(&Local)), None))
    }

    /// What is known about the work of a message, without guessing.
    fn stamp_work(&self, message: &RoomMessage, width: f32) -> Option<String> {
        let work = message
            .assignment_id
            .as_ref()
            .or_else(|| {
                let target = message.target.as_ref()?;
                (!target.bot).then_some(&target.id)
            })
            .and_then(|id| self.rooms.page.workers.get(id));
        let task = message
            .work_title
            .as_deref()
            .or_else(|| work.map(|work| work.title.as_str()));
        let project = self.room_name(&message.project_id);
        work_line(width, task, project.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(year: i32, month: u32, day: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, 9, 5, 0)
            .single()
            .unwrap()
    }

    #[test]
    fn management_room_stamp_says_today_yesterday_or_the_date() {
        let now = at(2027, 1, 1);
        assert_eq!(when(now, now), When::Today("09:05".into()));
        assert_eq!(when(at(2026, 12, 31), now), When::Yesterday("09:05".into()));
        assert_eq!(
            when(at(2026, 12, 20), now),
            When::Before("2026-12-20 09:05".into())
        );
        assert_eq!(
            when(at(2027, 3, 1), at(2027, 3, 10)),
            When::Before("03-01 09:05".into())
        );
    }

    #[test]
    fn management_room_stamp_names_work_only_where_it_fits() {
        assert_eq!(work_line(900., None, Some("alera")), None);
        assert_eq!(work_line(390., Some("Fix"), Some("alera")), None);
        assert_eq!(
            work_line(900., Some("Fix"), Some("alera")).as_deref(),
            Some("Fix · alera")
        );
        let long = "a".repeat(80);
        assert_eq!(
            work_line(900., Some(&long), Some("alera")),
            Some(long.clone())
        );
    }
}
