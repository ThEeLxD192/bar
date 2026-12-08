//! Reminders and alarms of the calendar: kept in
//! ~/.local/share/bar/reminders.json, checked every minute. A
//! reminder sends a notification; an alarm rings (sound and a critical
//! notification with Snooze) until stopped.

use crate::state::Hub;
use chrono::Datelike;
use chrono::Local;
use chrono::NaiveDate;
use chrono::NaiveDateTime;
use chrono::Timelike;
use serde::Deserialize;
use serde::Serialize;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;

const SOUND: &str = "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga";
const SNOOZE_MINUTES: i64 = 5;
const MAX_SOUND_PLAYS: u32 = 14;
const SOUND_START_VOLUME: f32 = 0.15;
const SOUND_RAMP_PLAYS: u32 = 5;
const ALARM_GRACE_MS: i64 = 10 * 60 * 1000;
const REMINDER_GRACE_MS: i64 = 2 * 60 * 1000;
const KEEP_DONE_DAYS: i64 = 30;
pub const REPEAT_MODES: [&str; 6] = ["none", "daily", "weekdays", "weekly", "monthly", "yearly"];

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub date: String,
    pub time: String,
    pub kind: String,
    pub repeat: String,
    #[serde(default, rename = "firedUntil")]
    pub fired_until: String,
}

impl Reminder {
    pub fn is_alarm(&self) -> bool {
        self.kind == "alarm"
    }

    /// A one-time reminder that already went off.
    pub fn done(&self) -> bool {
        self.repeat == "none" && !self.fired_until.is_empty()
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Snooze {
    pub id: String,
    pub title: String,
    /// Milliseconds since the epoch.
    pub at: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Ringing {
    pub key: String,
    pub reminder_id: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct Reminders {
    pub list: Vec<Reminder>,
    pub snoozes: Vec<Snooze>,
    pub loaded: bool,
    pub writable: bool,
    pub error: String,
    pub ringing: Vec<Ringing>,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    reminders: Vec<serde_json::Value>,
    #[serde(default)]
    snoozes: Vec<serde_json::Value>,
}

pub struct Fields {
    pub title: String,
    pub date: String,
    pub time: String,
    pub kind: String,
    pub repeat: String,
}

pub enum Cmd {
    Add(Fields),
    Update(String, Fields),
    Remove(String),
    Stop(String),
    Snooze(String),
    /// From the alarm's notification process: it ended (closed or snoozed).
    NotificationEnded(String, bool),
    FileChanged,
    Check,
    SoundEnded,
}

static CMD: OnceLock<Sender<Cmd>> = OnceLock::new();

pub fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(cmd);
    }
}

fn file() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(super::home()).join(".local/share"));
    data.join("bar/reminders.json")
}

pub fn pad2(n: u32) -> String {
    format!("{n:02}")
}

pub fn date_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn stamp_of(at: NaiveDateTime) -> String {
    at.format("%Y-%m-%dT%H:%M").to_string()
}

pub fn parse_date(key: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(key, "%Y-%m-%d").ok()
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1) } else { NaiveDate::from_ymd_opt(year, month + 1, 1) };
    next.and_then(|n| n.pred_opt()).map(|d| d.day()).unwrap_or(31)
}

/// "9", "9:30", "0930", "9.30", "9h30" → "09:30"; "" if not a time.
pub fn normalize_time(text: &str) -> String {
    let t = text.trim();
    let digits_end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (h, rest) = t.split_at(digits_end);
    let (hours, minutes) = if rest.is_empty() && h.len() == 4 {
        (&h[..2], &h[2..])
    } else if rest.is_empty() {
        (h, "00")
    } else {
        let rest = rest.trim_start();
        let rest = rest.strip_prefix([':', '.', 'h']).unwrap_or(rest).trim_start();
        (h, rest)
    };
    if hours.is_empty() || hours.len() > 2 || minutes.len() != 2 || !minutes.chars().all(|c| c.is_ascii_digit()) {
        return String::new();
    }
    let (Ok(hh), Ok(mm)) = (hours.parse::<u32>(), minutes.parse::<u32>()) else { return String::new() };
    if hh > 23 || mm > 59 {
        return String::new();
    }
    format!("{hh:02}:{mm:02}")
}

fn valid(r: &Reminder) -> bool {
    parse_date(&r.date).is_some() && normalize_time(&r.time) == r.time && (r.kind == "reminder" || r.kind == "alarm") && REPEAT_MODES.contains(&r.repeat.as_str())
}

pub fn occurs_on(r: &Reminder, day: NaiveDate) -> bool {
    let Some(start) = parse_date(&r.date) else { return false };
    if day < start {
        return false;
    }
    match r.repeat.as_str() {
        "daily" => true,
        "weekdays" => day.weekday().number_from_monday() <= 5,
        "weekly" => day.weekday() == start.weekday(),
        "monthly" => day.day() == start.day().min(days_in_month(day.year(), day.month())),
        "yearly" => day.month() == start.month() && day.day() == start.day().min(days_in_month(day.year(), day.month())),
        _ => day == start,
    }
}

/// The reminders of a day, by time then title.
pub fn on(list: &[Reminder], day: NaiveDate) -> Vec<Reminder> {
    let mut v: Vec<Reminder> = list.iter().filter(|r| occurs_on(r, day)).cloned().collect();
    v.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| a.title.cmp(&b.title)));
    v
}

fn latest_occurrence(r: &Reminder, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let time = chrono::NaiveTime::parse_from_str(&r.time, "%H:%M").ok()?;
    let start = parse_date(&r.date)?;
    for i in 0..=366 {
        let day = now.date() - chrono::Duration::days(i);
        if day < start {
            return None;
        }
        if !occurs_on(r, day) {
            continue;
        }
        let at = day.and_time(time);
        if at <= now {
            return Some(at);
        }
    }
    None
}

pub fn repeat_label(repeat: &str) -> &'static str {
    match repeat {
        "daily" => "Daily",
        "weekdays" => "Weekdays",
        "weekly" => "Weekly",
        "monthly" => "Monthly",
        "yearly" => "Yearly",
        _ => "Once",
    }
}

fn new_id() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut x = ms as u64 ^ (std::process::id() as u64) << 20;
    let mut out = String::new();
    let mut n = ms;
    while n > 0 {
        out.insert(0, std::char::from_digit((n % 36) as u32, 36).unwrap());
        n /= 36;
    }
    for _ in 0..6 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push(std::char::from_digit((x % 36) as u32, 36).unwrap());
    }
    out
}

fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

fn when_text(at: NaiveDateTime, now: NaiveDateTime) -> String {
    if at.date() == now.date() { at.format("%H:%M").to_string() } else { at.format("%a %-d %b %H:%M").to_string() }
}

fn notify(summary: &str, body: &str, icon: &str) {
    super::exec_detached(&["notify-send", "-a", "Calendar", "-i", icon, "-u", "normal", summary, body]);
}

struct Service {
    hub: Arc<Hub>,
    /// Only one bar may fire: a test bar next to Quickshell must not.
    fire: bool,
    last_json: String,
    /// Notification ids of the ringing alarms, by key.
    notification_ids: std::collections::HashMap<String, Arc<std::sync::Mutex<Option<u32>>>>,
    sound_plays: u32,
    sound_running: bool,
}

impl Service {
    fn state(&self) -> std::sync::MutexGuard<'_, crate::state::State> {
        self.hub.read()
    }

    fn load(&mut self) {
        let path = file();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.hub.update(|s| {
                    let r = &mut s.reminders;
                    r.list.clear();
                    r.snoozes.clear();
                    r.error.clear();
                    r.writable = true;
                    r.loaded = true;
                    true
                });
                return;
            }
            Err(_) => {
                self.hub.update(|s| {
                    s.reminders.error = format!("Cannot read {}", path.display());
                    s.reminders.writable = false;
                    s.reminders.loaded = true;
                    true
                });
                return;
            }
        };
        if text == self.last_json && self.state().reminders.loaded {
            return;
        }
        let Ok(data) = serde_json::from_str::<File>(&text) else {
            self.hub.update(|s| {
                s.reminders.error = format!("Invalid {}, not saving changes", path.display());
                s.reminders.writable = false;
                s.reminders.loaded = true;
                true
            });
            return;
        };
        let list: Vec<Reminder> = data.reminders.into_iter().filter_map(|v| serde_json::from_value::<Reminder>(v).ok()).filter(valid).collect();
        let snoozes: Vec<Snooze> = data.snoozes.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
        self.last_json = to_json(&list, &snoozes);
        self.hub.update(|s| {
            let r = &mut s.reminders;
            r.list = list;
            r.snoozes = snoozes;
            r.error.clear();
            r.writable = true;
            r.loaded = true;
            true
        });
        self.check();
    }

    fn save(&mut self) {
        let (json, path) = {
            let s = self.state();
            (to_json(&s.reminders.list, &s.reminders.snoozes), file())
        };
        if json == self.last_json {
            return;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Written whole and synced, then renamed: the watcher never reads
        // half a file, and a crash right after leaves the old or the new
        // one, not an empty one.
        let tmp = path.with_extension("json.tmp");
        let written = (|| {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, &path)
        })();
        match written {
            // Only what reached the disk counts as saved: after a failure
            // (disk full) the next change tries again.
            Ok(()) => {
                self.last_json = json;
                self.hub.update(|s| {
                    let had = s.reminders.error.starts_with("Cannot write");
                    if had {
                        s.reminders.error.clear();
                    }
                    had
                });
            }
            Err(_) => {
                let _ = std::fs::remove_file(&tmp);
                self.hub.update(|s| {
                    s.reminders.error = format!("Cannot write {}", path.display());
                    true
                });
            }
        }
    }

    fn with_fired_until(mut r: Reminder) -> Reminder {
        r.fired_until = latest_occurrence(&r, Local::now().naive_local()).map(stamp_of).unwrap_or_default();
        r
    }

    fn make(id: String, f: Fields, old_date: Option<&str>) -> Option<Reminder> {
        let r = Self::with_fired_until(Reminder {
            id,
            title: f.title.trim().to_owned(),
            date: if f.date.is_empty() { old_date.unwrap_or("").to_owned() } else { f.date },
            time: normalize_time(&f.time),
            kind: if f.kind == "alarm" { "alarm".into() } else { "reminder".into() },
            repeat: if REPEAT_MODES.contains(&f.repeat.as_str()) { f.repeat } else { "none".into() },
            fired_until: String::new(),
        });
        (!r.title.is_empty() && valid(&r)).then_some(r)
    }

    fn check(&mut self) {
        let (loaded, writable) = {
            let s = self.state();
            (s.reminders.loaded, s.reminders.writable)
        };
        if !self.fire || !loaded || !writable {
            return;
        }
        let now = Local::now().naive_local();
        let cutoff = date_key(now.date() - chrono::Duration::days(KEEP_DONE_DAYS));
        let (list, snoozes) = {
            let s = self.state();
            (s.reminders.list.clone(), s.reminders.snoozes.clone())
        };
        let mut changed = false;
        let kept: Vec<Reminder> = list.into_iter().filter(|r| !(r.done() && r.date < cutoff)).collect();
        let before = self.state().reminders.list.len();
        if kept.len() != before {
            changed = true;
        }
        let mut fired = Vec::new();
        let list: Vec<Reminder> = kept
            .into_iter()
            .map(|mut r| {
                let Some(at) = latest_occurrence(&r, now) else { return r };
                let stamp = stamp_of(at);
                if !r.fired_until.is_empty() && stamp <= r.fired_until {
                    return r;
                }
                changed = true;
                fired.push((r.clone(), at));
                r.fired_until = stamp;
                r
            })
            .collect();
        let now_ms = now_ms() as f64;
        let (due, later): (Vec<Snooze>, Vec<Snooze>) = snoozes.into_iter().partition(|s| s.at <= now_ms);
        if !due.is_empty() {
            changed = true;
        }
        if changed {
            self.hub.update(|s| {
                s.reminders.list = list;
                s.reminders.snoozes = later;
                true
            });
            self.save();
        }
        for (r, at) in fired {
            let late = (now - at).num_milliseconds();
            if r.is_alarm() {
                if late > ALARM_GRACE_MS {
                    notify(&r.title, &format!("Missed alarm · {}", when_text(at, now)), "alarm-clock");
                } else {
                    self.ring(&r.id, &r.title, &format!("Alarm · {}", when_text(at, now)));
                }
            } else {
                let body = format!("{}{}", if late > REMINDER_GRACE_MS { "Missed · " } else { "" }, when_text(at, now));
                notify(&r.title, &body, "x-office-calendar");
            }
        }
        for s in due {
            let at = chrono::DateTime::from_timestamp_millis(s.at as i64).map(|d| d.with_timezone(&Local).naive_local()).unwrap_or(now);
            if now_ms - s.at > ALARM_GRACE_MS as f64 {
                super::exec_detached(&["notify-send", "-a", "Calendar", "-i", "alarm-clock", "-u", "normal", "Missed alarm", &s.title]);
            } else {
                self.ring(&s.id, &s.title, &format!("Snoozed alarm · {}", when_text(at, now)));
            }
        }
    }

    fn ring(&mut self, reminder_id: &str, title: &str, body: &str) {
        let key = new_id();
        self.hub.update(|s| {
            s.reminders.ringing.push(Ringing { key: key.clone(), reminder_id: reminder_id.into(), title: title.into(), body: body.into() });
            true
        });
        // The notification: its id comes first on stdout, then the action.
        let id_slot = Arc::new(std::sync::Mutex::new(None));
        self.notification_ids.insert(key.clone(), id_slot.clone());
        let child = std::process::Command::new("notify-send")
            .args(["-a", "Alarm", "-i", "alarm-clock", "-u", "critical", "-p"])
            .arg("-A")
            .arg(format!("snooze=Snooze {SNOOZE_MINUTES} min"))
            .arg(title)
            .arg(format!("{body}\nMiddle-click: snooze {SNOOZE_MINUTES} min"))
            .stdout(std::process::Stdio::piped())
            .spawn();
        if let Ok(mut child) = child {
            let stdout = child.stdout.take();
            std::thread::spawn(move || {
                let mut snoozed = false;
                if let Some(out) = stdout {
                    for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                        let v = line.trim();
                        let mut slot = id_slot.lock().unwrap();
                        if slot.is_none() && let Ok(n) = v.parse() {
                            *slot = Some(n);
                        } else if v == "snooze" {
                            snoozed = true;
                        }
                    }
                }
                let _ = child.wait();
                send(Cmd::NotificationEnded(key, snoozed));
            });
        }
        self.sound_plays = 0;
        if !self.sound_running {
            self.play();
        }
    }

    fn play(&mut self) {
        self.sound_running = true;
        let k = (self.sound_plays as f32 / SOUND_RAMP_PLAYS as f32).min(1.0);
        let volume = (SOUND_START_VOLUME + (1.0 - SOUND_START_VOLUME) * k).min(1.0);
        std::thread::spawn(move || {
            let _ = std::process::Command::new("pw-play").args(["--volume", &format!("{volume:.2}"), SOUND]).status();
            std::thread::sleep(Duration::from_millis(400));
            send(Cmd::SoundEnded);
        });
    }

    fn finish(&mut self, key: &str, close_notification: bool) {
        let found = self.hub.update_with(|s| {
            let before = s.reminders.ringing.len();
            s.reminders.ringing.retain(|r| r.key != key);
            before != s.reminders.ringing.len()
        });
        if !found {
            return;
        }
        if let Some(slot) = self.notification_ids.remove(key)
            && close_notification
            && let Some(id) = *slot.lock().unwrap()
        {
            super::exec_detached(&[
                "gdbus",
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.CloseNotification",
                &id.to_string(),
            ]);
        }
    }

    fn snooze(&mut self, key: &str) {
        let alarm = self.state().reminders.ringing.iter().find(|r| r.key == key).cloned();
        let Some(alarm) = alarm else { return };
        self.hub.update(|s| {
            s.reminders.snoozes.push(Snooze { id: alarm.reminder_id.clone(), title: alarm.title.clone(), at: (now_ms() + SNOOZE_MINUTES * 60_000) as f64 });
            true
        });
        self.finish(key, true);
        self.save();
    }

    fn handle(&mut self, cmd: Cmd) {
        let writable = self.state().reminders.writable;
        match cmd {
            Cmd::Add(f) => {
                if let (true, Some(r)) = (writable, Self::make(new_id(), f, None)) {
                    self.hub.update(|s| {
                        s.reminders.list.push(r);
                        true
                    });
                    self.save();
                }
            }
            Cmd::Update(id, f) => {
                let old = self.state().reminders.list.iter().find(|r| r.id == id).cloned();
                if let (true, Some(old)) = (writable, old)
                    && let Some(r) = Self::make(id.clone(), f, Some(&old.date))
                {
                    self.hub.update(|s| {
                        for slot in s.reminders.list.iter_mut().filter(|x| x.id == id) {
                            *slot = r.clone();
                        }
                        true
                    });
                    self.save();
                }
            }
            Cmd::Remove(id) => {
                if !writable {
                    return;
                }
                let keys: Vec<String> = self.hub.update_with(|s| {
                    s.reminders.list.retain(|r| r.id != id);
                    s.reminders.snoozes.retain(|x| x.id != id);
                    s.reminders.ringing.iter().filter(|r| r.reminder_id == id).map(|r| r.key.clone()).collect()
                });
                for k in keys {
                    self.finish(&k, true);
                }
                self.save();
            }
            Cmd::Stop(key) => self.finish(&key, true),
            Cmd::Snooze(key) => self.snooze(&key),
            Cmd::NotificationEnded(key, snoozed) => {
                if snoozed {
                    self.snooze(&key);
                } else {
                    self.finish(&key, false);
                }
            }
            Cmd::FileChanged => self.load(),
            Cmd::Check => self.check(),
            Cmd::SoundEnded => {
                self.sound_running = false;
                self.sound_plays += 1;
                if !self.state().reminders.ringing.is_empty() && self.sound_plays < MAX_SOUND_PLAYS {
                    self.play();
                }
            }
        }
    }
}

fn to_json(list: &[Reminder], snoozes: &[Snooze]) -> String {
    #[derive(Serialize)]
    struct Out<'a> {
        version: u32,
        reminders: &'a [Reminder],
        snoozes: &'a [Snooze],
    }
    let mut s = serde_json::to_string_pretty(&Out { version: 1, reminders: list, snoozes }).unwrap_or_default();
    s.push('\n');
    s
}

/// `fire`: whether this bar fires reminders and rings alarms.
pub fn spawn(hub: Arc<Hub>, fire: bool) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = CMD.set(tx.clone());
    crate::state::spawn("reminders-watch", || super::watch_file(&file(), || send(Cmd::FileChanged)));
    // Every minute on the minute, and every 30 s (after a suspend).
    std::thread::spawn(move || {
        loop {
            let now = Local::now();
            let to_minute = 60 - now.second() as u64;
            std::thread::sleep(Duration::from_secs(to_minute.min(30)));
            let _ = tx.send(Cmd::Check);
        }
    });
    crate::state::spawn("reminders", move || {
        let mut service = Service { hub, fire, last_json: String::new(), notification_ids: Default::default(), sound_plays: 0, sound_running: false };
        service.load();
        for cmd in rx {
            service.handle(cmd);
        }
    });
}
