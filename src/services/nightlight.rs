//! Night light: hyprsunset run by the user unit hyprsunset.service. Its
//! timers switch it on at night and off in the morning; the bar adds a
//! manual switch, the temperature and the schedule.
//!
//! - State: systemd's D-Bus (the unit's ActiveState), followed through its
//!   PropertiesChanged signals, so the timers' changes show up too.
//! - Temperature: saved to `nightlight.env`, which the unit reads at start,
//!   and sent to a running hyprsunset (`hyprctl hyprsunset temperature`).
//! - Schedule: the timers' times and whether they are enabled, changed by
//!   scripts/nightlight.sh (drop-ins, then it applies the new state).

use crate::state::Hub;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;
use zbus::zvariant::OwnedObjectPath;

pub const MIN_TEMP: i32 = 2500;
pub const MAX_TEMP: i32 = 6000;
pub const DEFAULT_TEMP: i32 = 4000;
pub const TEMP_STEP: i32 = 100;
const UNIT: &str = "hyprsunset.service";
const ON_TIMER: &str = "hyprsunset.timer";
const OFF_TIMER: &str = "hyprsunset-off.timer";

#[derive(Clone, PartialEq)]
pub struct NightLight {
    pub active: bool,
    /// Start or stop asked and not confirmed yet.
    pub pending: bool,
    pub temperature: i32,
    /// "20:00", "" if unknown.
    pub schedule_on: String,
    pub schedule_off: String,
    pub schedule_enabled: bool,
    pub schedule_pending: bool,
    pub schedule_error: String,
}

impl Default for NightLight {
    fn default() -> Self {
        NightLight {
            active: false,
            pending: false,
            temperature: DEFAULT_TEMP,
            schedule_on: String::new(),
            schedule_off: String::new(),
            schedule_enabled: false,
            schedule_pending: false,
            schedule_error: String::new(),
        }
    }
}

pub enum Cmd {
    SetActive(bool),
    Temperature(i32),
    /// New on / off times ("HH:MM").
    Schedule(String, String),
    ScheduleEnabled(bool),
}

static CMD: OnceLock<Sender<Cmd>> = OnceLock::new();

pub fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(cmd);
    }
}

pub fn clamp(value: i32) -> i32 {
    let stepped = ((value as f32 / TEMP_STEP as f32).round() as i32) * TEMP_STEP;
    stepped.clamp(MIN_TEMP, MAX_TEMP)
}

/// "HH:MM" plus `minutes`, around midnight.
pub fn shift_time(time: &str, minutes: i32) -> String {
    let mut parts = time.split(':').map(|p| p.parse::<i32>().unwrap_or(0));
    let total = parts.next().unwrap_or(0) * 60 + parts.next().unwrap_or(0) + minutes;
    let total = total.rem_euclid(1440);
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn env_file() -> std::path::PathBuf {
    super::state_home().join("nightlight.env")
}

fn script() -> String {
    super::script("nightlight.sh")
}

const SYSTEMD: &str = "org.freedesktop.systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

fn manager_call<B>(conn: &zbus::blocking::Connection, method: &str, body: &B) -> zbus::Result<zbus::message::Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    conn.call_method(Some(SYSTEMD), "/org/freedesktop/systemd1", Some(MANAGER), method, body)
}

fn unit_path(conn: &zbus::blocking::Connection, unit: &str) -> Option<OwnedObjectPath> {
    manager_call(conn, "LoadUnit", &(unit,)).ok()?.body().deserialize().ok()
}

fn active_state(conn: &zbus::blocking::Connection) -> Option<String> {
    let path = unit_path(conn, UNIT)?;
    super::prop(conn, SYSTEMD, path.as_str(), "org.freedesktop.systemd1.Unit", "ActiveState")
}

/// The time of a timer's first OnCalendar ("20:00").
fn timer_time(conn: &zbus::blocking::Connection, timer: &str) -> String {
    let Some(path) = unit_path(conn, timer) else { return String::new() };
    let calendars: Vec<(String, String, u64)> =
        super::prop(conn, SYSTEMD, path.as_str(), "org.freedesktop.systemd1.Timer", "TimersCalendar").unwrap_or_default();
    calendars
        .iter()
        .find_map(|(_, spec, _)| {
            let time = spec.split_whitespace().nth(1)?;
            (time.len() >= 5).then(|| time[..5].to_owned())
        })
        .unwrap_or_default()
}

fn timer_enabled(conn: &zbus::blocking::Connection) -> bool {
    manager_call(conn, "GetUnitFileState", &(ON_TIMER,))
        .ok()
        .and_then(|m| m.body().deserialize::<String>().ok())
        .is_some_and(|s| s == "enabled")
}

fn read_temperature() -> i32 {
    std::fs::read_to_string(env_file())
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("NIGHTLIGHT_TEMP=")?.trim().parse().ok()))
        .map(clamp)
        .unwrap_or(DEFAULT_TEMP)
}

pub fn spawn(hub: Arc<Hub>) {
    let Some(conn) = super::session() else { return };
    let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
    let _ = CMD.set(tx);

    // State now, then the unit's signals (systemd sends them only to
    // subscribed clients).
    let hub_signals = hub.clone();
    crate::state::spawn("nightlight-signals", move || {
        let read_state = |hub: &Hub| {
            let active = active_state(conn);
            hub.update(|s| {
                let before = s.night.clone();
                match active.as_deref() {
                    Some("active") => {
                        s.night.active = true;
                        s.night.pending = false;
                    }
                    Some("inactive" | "failed") | None => {
                        s.night.active = false;
                        s.night.pending = false;
                    }
                    _ => {}
                }
                s.night != before
            });
        };
        let _ = manager_call(conn, "Subscribe", &());
        let schedule = (timer_time(conn, ON_TIMER), timer_time(conn, OFF_TIMER), timer_enabled(conn));
        hub_signals.update(|s| {
            s.night.temperature = read_temperature();
            s.night.schedule_on = schedule.0;
            s.night.schedule_off = schedule.1;
            s.night.schedule_enabled = schedule.2;
            true
        });
        read_state(&hub_signals);
        let Some(path) = unit_path(conn, UNIT) else { return };
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(SYSTEMD)
            .and_then(|b| b.path(path.as_str().to_owned()))
            .map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(16)) else { return };
        for _ in iter {
            read_state(&hub_signals);
        }
    });

    crate::state::spawn("nightlight", move || {
        // Temperature and schedule changes wait for a pause, so stepping
        // through values runs one command.
        let mut temp_due: Option<std::time::Instant> = None;
        let mut schedule_due: Option<std::time::Instant> = None;
        loop {
            let wait = [temp_due, schedule_due]
                .iter()
                .flatten()
                .map(|t| t.saturating_duration_since(std::time::Instant::now()))
                .min()
                .unwrap_or(Duration::from_secs(3600));
            match rx.recv_timeout(wait) {
                Ok(Cmd::SetActive(on)) => {
                    let skip = {
                        let s = hub.read();
                        s.night.pending || s.night.active == on
                    };
                    if skip {
                        continue;
                    }
                    hub.update(|s| {
                        s.night.pending = true;
                        true
                    });
                    let method = if on { "StartUnit" } else { "StopUnit" };
                    if let Err(e) = manager_call(conn, method, &(UNIT, "replace")) {
                        log::warn!("night light {method}: {e}");
                        hub.update(|s| {
                            s.night.pending = false;
                            true
                        });
                    }
                }
                Ok(Cmd::Temperature(t)) => {
                    let t = clamp(t);
                    hub.update(|s| {
                        let changed = s.night.temperature != t;
                        s.night.temperature = t;
                        changed
                    });
                    temp_due = Some(std::time::Instant::now() + Duration::from_millis(120));
                }
                Ok(Cmd::Schedule(on, off)) => {
                    let valid = |t: &str| t.len() == 5 && chrono::NaiveTime::parse_from_str(t, "%H:%M").is_ok();
                    if !valid(&on) || !valid(&off) || on == off {
                        continue;
                    }
                    hub.update(|s| {
                        s.night.schedule_on = on;
                        s.night.schedule_off = off;
                        true
                    });
                    schedule_due = Some(std::time::Instant::now() + Duration::from_millis(900));
                }
                Ok(Cmd::ScheduleEnabled(enabled)) => {
                    let skip = {
                        let s = hub.read();
                        s.night.schedule_pending || s.night.schedule_enabled == enabled
                    };
                    if !skip {
                        run_schedule(&hub, conn, &[if enabled { "enable" } else { "disable" }]);
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    let now = std::time::Instant::now();
                    if temp_due.is_some_and(|t| t <= now) {
                        temp_due = None;
                        let (t, active) = {
                            let s = hub.read();
                            (s.night.temperature, s.night.active)
                        };
                        if let Err(e) = std::fs::write(env_file(), format!("NIGHTLIGHT_TEMP={t}\n")) {
                            log::warn!("night light: {e}");
                        }
                        if active {
                            super::exec_detached(&["hyprctl", "hyprsunset", "temperature", &t.to_string()]);
                        }
                    }
                    if schedule_due.is_some_and(|t| t <= now) {
                        schedule_due = None;
                        let (on, off) = {
                            let s = hub.read();
                            (s.night.schedule_on.clone(), s.night.schedule_off.clone())
                        };
                        run_schedule(&hub, conn, &["set", &on, &off]);
                    }
                }
                Err(_) => return,
            }
        }
    });
}

/// nightlight.sh with `args`, waited for (this thread has nothing else to
/// do meanwhile), then the schedule and state read again.
fn run_schedule(hub: &Hub, conn: &zbus::blocking::Connection, args: &[&str]) {
    hub.update(|s| {
        s.night.schedule_pending = true;
        s.night.schedule_error.clear();
        true
    });
    let out = std::process::Command::new(script()).args(args).output();
    let error = match out {
        Ok(o) if o.status.success() => String::new(),
        Ok(o) => {
            let e = String::from_utf8_lossy(&o.stderr).trim().to_owned();
            if e.is_empty() { "Could not change the schedule".into() } else { e }
        }
        Err(e) => e.to_string(),
    };
    let schedule = (timer_time(conn, ON_TIMER), timer_time(conn, OFF_TIMER), timer_enabled(conn));
    hub.update(|s| {
        s.night.schedule_pending = false;
        s.night.schedule_error = error;
        s.night.schedule_on = schedule.0;
        s.night.schedule_off = schedule.1;
        s.night.schedule_enabled = schedule.2;
        true
    });
}
