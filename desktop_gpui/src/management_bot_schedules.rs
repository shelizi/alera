//! Bot schedules as the apps show and edit them. The Host plans and runs them.
use chrono::{DateTime, Local, NaiveDateTime, NaiveTime, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const MAX_TASK: usize = 8000;
pub const SCHEDULE_NAME: &str = "Give the schedule a name of up to 80 characters.";
pub const SCHEDULE_TASK: &str = "Describe the task in up to 8,000 characters.";
pub const SCHEDULE_TIME: &str = "Enter the time as HH:MM, for example 09:00.";
pub const SCHEDULE_DATE: &str = "Enter the date as YYYY-MM-DD.";
pub const SCHEDULE_FUTURE: &str = "Choose a time in the future.";
pub const SCHEDULE_CRON: &str = "Enter a cron expression with five fields.";
pub const SCHEDULE_COUNTDOWN: &str = "Enter a countdown between 1 second and 30 days.";
const MAX_COUNTDOWN_SECONDS: u64 = 30 * 24 * 3600;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BotSchedule {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub prompt: String,
    pub schedule: Value,
    pub enabled: bool,
    pub session_id: Option<String>,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub last_result: Option<String>,
    pub last_error: Option<String>,
    pub deliver_to_group_chat: bool,
    pub countdown_seconds: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frequency {
    Hourly,
    #[default]
    Daily,
    Weekdays,
    Weekly,
    Once,
    Countdown,
    Custom,
}

impl Frequency {
    pub const ALL: [Self; 7] = [
        Self::Hourly,
        Self::Daily,
        Self::Weekdays,
        Self::Weekly,
        Self::Once,
        Self::Countdown,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hourly => "Every Hour",
            Self::Daily => "Every Day",
            Self::Weekdays => "Weekdays",
            Self::Weekly => "Every Week",
            Self::Once => "Once",
            Self::Countdown => "Countdown",
            Self::Custom => "Custom Cron",
        }
    }
}

/// Weekdays in cron order.
pub const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleForm {
    pub frequency: Frequency,
    pub time: String,
    pub day: usize,
    pub date: String,
    pub cron: String,
    pub countdown: String,
    pub countdown_unit: u64,
}

impl ScheduleForm {
    pub fn new(now: DateTime<Local>) -> Self {
        Self {
            frequency: Frequency::Daily,
            time: "09:00".into(),
            day: 1,
            date: (now + chrono::Duration::days(1))
                .format("%Y-%m-%d")
                .to_string(),
            cron: "0 9 * * *".into(),
            countdown: "15".into(),
            countdown_unit: 60,
        }
    }

    pub fn countdown_seconds(&self) -> Result<u64, &'static str> {
        let amount = self
            .countdown
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or(SCHEDULE_COUNTDOWN)?;
        let total = amount
            .checked_mul(self.countdown_unit)
            .filter(|seconds| (1..=MAX_COUNTDOWN_SECONDS).contains(seconds))
            .ok_or(SCHEDULE_COUNTDOWN)?;
        Ok(total)
    }

    /// A schedule this form cannot express is shown as its cron expression.
    pub fn read(schedule: &Value, now: DateTime<Local>) -> Self {
        let mut form = Self::new(now);
        if let Some(at) = local(schedule["oneTime"]["at"].as_str()) {
            form.frequency = Frequency::Once;
            form.time = at.format("%H:%M").to_string();
            form.date = at.format("%Y-%m-%d").to_string();
            return form;
        }
        let cron = schedule["recurring"]["cron"].as_str().unwrap_or_default();
        form.cron = cron.to_owned();
        form.frequency = Frequency::Custom;
        let parts: Vec<&str> = cron.split_whitespace().collect();
        let [minute, hour, "*", "*", day] = parts[..] else {
            return form;
        };
        let number = |text: &str| text.parse::<u32>().ok();
        let Some(minute) = number(minute).filter(|minute| *minute < 60) else {
            return form;
        };
        if hour == "*" && day == "*" {
            form.frequency = Frequency::Hourly;
            form.time = format!("00:{minute:02}");
            return form;
        }
        let Some(hour) = number(hour).filter(|hour| *hour < 24) else {
            return form;
        };
        let weekday = DAYS
            .iter()
            .position(|name| name[..3].eq_ignore_ascii_case(day))
            .or_else(|| number(day).map(|day| day as usize % 7));
        form.frequency = match (day, weekday) {
            ("*", _) => Frequency::Daily,
            ("1-5" | "MON-FRI", _) => Frequency::Weekdays,
            (_, Some(weekday)) => {
                form.day = weekday;
                Frequency::Weekly
            }
            _ => return form,
        };
        form.time = format!("{hour:02}:{minute:02}");
        form
    }

    /// The Host fills in its own time zone for an empty one.
    pub fn build(&self, zone: &str, now: DateTime<Utc>) -> Result<Value, &'static str> {
        let time = || {
            NaiveTime::parse_from_str(self.time.trim(), "%H:%M")
                .map(|time| (time.minute(), time.hour(), time))
                .map_err(|_| SCHEDULE_TIME)
        };
        let cron = match self.frequency {
            Frequency::Hourly => format!("{} * * * *", time()?.0),
            Frequency::Daily => format!("{} {} * * *", time()?.0, time()?.1),
            Frequency::Weekdays => format!("{} {} * * 1-5", time()?.0, time()?.1),
            Frequency::Weekly => format!("{} {} * * {}", time()?.0, time()?.1, self.day),
            Frequency::Custom => {
                if self.cron.split_whitespace().count() != 5 {
                    return Err(SCHEDULE_CRON);
                }
                self.cron.trim().to_owned()
            }
            Frequency::Countdown => {
                let seconds = self.countdown_seconds()?;
                let at = now + chrono::Duration::seconds(seconds as i64);
                return Ok(json!({"oneTime":{"at":at.to_rfc3339(),"timezone":zone}}));
            }
            Frequency::Once => {
                let date = chrono::NaiveDate::parse_from_str(self.date.trim(), "%Y-%m-%d")
                    .map_err(|_| SCHEDULE_DATE)?;
                let at = Local
                    .from_local_datetime(&NaiveDateTime::new(date, time()?.2))
                    .earliest()
                    .ok_or(SCHEDULE_TIME)?
                    .with_timezone(&Utc);
                if at <= now {
                    return Err(SCHEDULE_FUTURE);
                }
                return Ok(json!({"oneTime":{"at":at.to_rfc3339(),"timezone":zone}}));
            }
        };
        Ok(json!({"recurring":{"cron":cron,"timezone":zone}}))
    }

    /// When it runs, in the words of `text`.
    pub fn describe(&self, text: impl Fn(&str) -> String) -> String {
        let label = text(self.frequency.label());
        match self.frequency {
            Frequency::Hourly => {
                let minute = self.time.split(':').nth(1).unwrap_or("00");
                format!("{label} (:{minute})")
            }
            Frequency::Daily | Frequency::Weekdays => format!("{label} {}", self.time),
            Frequency::Weekly => {
                format!("{label} · {} {}", text(DAYS[self.day % 7]), self.time)
            }
            Frequency::Once => format!("{label} · {} {}", self.date, self.time),
            Frequency::Countdown => {
                let unit = match self.countdown_unit {
                    3600 => "Hours",
                    60 => "Minutes",
                    _ => "Seconds",
                };
                format!("{label} · {} {}", self.countdown.trim(), text(unit))
            }
            Frequency::Custom => format!("{label} · {}", self.cron),
        }
    }
}

pub fn format_countdown(seconds: u64, text: impl Fn(&str) -> String) -> String {
    if seconds.is_multiple_of(3600) {
        format!("{} {}", seconds / 3600, text("Hours"))
    } else if seconds.is_multiple_of(60) {
        format!("{} {}", seconds / 60, text("Minutes"))
    } else {
        format!("{seconds} {}", text("Seconds"))
    }
}

fn local(at: Option<&str>) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(at?)
        .ok()
        .map(|at| at.with_timezone(&Local))
}

pub fn local_time(at: Option<&str>) -> Option<String> {
    local(at).map(|at| at.format("%Y-%m-%d %H:%M").to_string())
}

pub fn result_label(result: &str) -> &'static str {
    match result {
        "running" => "Working",
        "needsYou" => "Needs You",
        "done" => "Done",
        "missed" => "Missed",
        _ => "Failed",
    }
}

impl BotSchedule {
    pub fn zone(&self) -> &str {
        self.schedule["oneTime"]["timezone"]
            .as_str()
            .or(self.schedule["recurring"]["timezone"].as_str())
            .unwrap_or_default()
    }

    pub fn running(&self) -> bool {
        matches!(self.last_result.as_deref(), Some("running" | "needsYou"))
    }

    /// Only what an editor owns. The Host keeps the results.
    pub fn save_request(&self) -> Result<Value, &'static str> {
        let name = self.name.trim();
        if name.is_empty() || name.encode_utf16().count() > 80 {
            return Err(SCHEDULE_NAME);
        }
        let prompt = self.prompt.trim();
        if prompt.is_empty() || prompt.encode_utf16().count() > MAX_TASK {
            return Err(SCHEDULE_TASK);
        }
        let mut request = json!({
            "id": self.id,
            "botId": self.bot_id,
            "name": name,
            "prompt": prompt,
            "schedule": self.schedule,
            "enabled": self.enabled,
            "deliverToGroupChat": self.deliver_to_group_chat,
        });
        if let Some(seconds) = self.countdown_seconds {
            request["countdownSeconds"] = json!(seconds);
        }
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap()
    }

    #[test]
    fn management_bot_schedule_forms_survive_a_round_trip() {
        let zone = "Asia/Taipei";
        for (cron, frequency, shown) in [
            ("30 * * * *", Frequency::Hourly, "Every Hour (:30)"),
            ("5 9 * * *", Frequency::Daily, "Every Day 09:05"),
            ("0 18 * * 1-5", Frequency::Weekdays, "Weekdays 18:00"),
            ("0 8 * * 0", Frequency::Weekly, "Every Week · Sunday 08:00"),
            (
                "*/10 9-17 1 * *",
                Frequency::Custom,
                "Custom Cron · */10 9-17 1 * *",
            ),
        ] {
            let value = json!({"recurring":{"cron":cron,"timezone":zone}});
            let form = ScheduleForm::read(&value, now());
            assert_eq!(form.frequency, frequency, "{cron}");
            assert_eq!(form.describe(str::to_owned), shown);
            assert_eq!(form.build(zone, now().to_utc()), Ok(value));
        }
        let named = json!({"recurring":{"cron":"0 8 * * FRI","timezone":""}});
        assert_eq!(ScheduleForm::read(&named, now()).day, 5);
    }

    /// The relay of the Host is tested with the same file.
    #[test]
    fn management_bot_schedule_requests_are_those_the_relay_takes() {
        let known: Value =
            serde_json::from_str(include_str!("../tests/fixtures/management_requests.json"))
                .unwrap();
        let mut item = BotSchedule {
            id: "10000000-0000-4000-8000-000000000001".into(),
            bot_id: "10000000-0000-4000-8000-000000000002".into(),
            name: "Morning".into(),
            prompt: "Check CI".into(),
            schedule: json!({"recurring":{"cron":"0 9 * * *","timezone":"Asia/Taipei"}}),
            enabled: true,
            ..Default::default()
        };
        assert_eq!(item.save_request().unwrap(), known["saveBotSchedule"][0]);
        item.schedule = json!({"oneTime":{"at":"2026-12-24T02:10:00Z","timezone":"Asia/Taipei"}});
        item.deliver_to_group_chat = true;
        item.countdown_seconds = Some(600);
        assert_eq!(item.save_request().unwrap(), known["saveBotSchedule"][1]);
    }

    #[test]
    fn management_bot_schedule_problems_are_explained_before_saving() {
        let mut form = ScheduleForm::new(now());
        form.time = "25:00".into();
        assert_eq!(form.build("", now().to_utc()), Err(SCHEDULE_TIME));
        form.frequency = Frequency::Once;
        form.time = "09:00".into();
        assert!(form.build("", now().to_utc()).is_ok());
        let later = form.build("", now().to_utc()).unwrap();
        assert_eq!(ScheduleForm::read(&later, now()), form);
        form.date = "2026-12-24".into();
        assert_eq!(form.build("", now().to_utc()), Err(SCHEDULE_FUTURE));
        form.frequency = Frequency::Custom;
        form.cron = "daily".into();
        assert_eq!(form.build("", now().to_utc()), Err(SCHEDULE_CRON));
        let mut item = BotSchedule {
            name: " Morning ".into(),
            prompt: "x".repeat(MAX_TASK),
            last_result: Some("done".into()),
            ..Default::default()
        };
        let request = item.save_request().unwrap();
        assert_eq!(request["name"], "Morning");
        assert_eq!(request.as_object().unwrap().len(), 7);
        assert_eq!(request["deliverToGroupChat"], false);
        form.frequency = Frequency::Countdown;
        form.countdown = "0".into();
        assert_eq!(form.build("", now().to_utc()), Err(SCHEDULE_COUNTDOWN));
        form.countdown = "10".into();
        form.countdown_unit = 60;
        let countdown = form.build("UTC", now().to_utc()).unwrap();
        assert!(countdown["oneTime"]["at"].is_string());
        item.prompt.push('x');
        assert_eq!(item.save_request(), Err(SCHEDULE_TASK));
    }
}
