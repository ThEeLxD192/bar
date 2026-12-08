//! Power profiles (power-profiles-daemon): the active one, which exist, and
//! why performance is limited. Followed through PropertiesChanged.

use crate::state::Hub;
use std::collections::HashMap;
use std::sync::Arc;
use zbus::zvariant::OwnedValue;

const DEST: &str = "org.freedesktop.UPower.PowerProfiles";
const PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

#[derive(Clone, Default, PartialEq)]
pub struct Power {
    pub available: bool,
    pub profile: String,
    pub has_performance: bool,
    pub degraded: String,
    /// The action waiting for "Yes" ("suspend", "restart"...), if any.
    pub action: String,
    pub error: String,
    /// Its command is running.
    pub pending: bool,
    /// The action worked: the popup closes.
    pub close: bool,
}

static HUB: std::sync::OnceLock<Arc<Hub>> = std::sync::OnceLock::new();

/// Runs the confirmed action; on failure the popup tells why, on success it
/// closes. Called while the popup draws, with the state locked: the state
/// changes only from the thread.
pub fn run(action: &str) {
    let Some(hub) = HUB.get().cloned() else { return };
    if action == "logout" {
        super::hyprland::dispatch("hl.dsp.exit()");
        return;
    }
    let args: Vec<String> = match action {
        "suspend" => vec!["systemctl".into(), "suspend".into()],
        "restart" => vec!["systemctl".into(), "reboot".into()],
        "shutdown" => vec!["systemctl".into(), "poweroff".into()],
        "windows" => vec![
            "sh".into(),
            "-c".into(),
            "n=$(efibootmgr | sed -n 's/^Boot\\([0-9A-F]\\{4\\}\\)\\* Windows Boot Manager.*/\\1/p' | head -n1); \
             [ -n \"$n\" ] || exit 3; \
             pkexec /usr/bin/efibootmgr --bootnext \"$n\" >/dev/null && systemctl reboot"
                .into(),
        ],
        _ => return,
    };
    let action = action.to_owned();
    std::thread::spawn(move || {
        hub.update(|s| {
            s.power.pending = true;
            s.power.error.clear();
            true
        });
        let code = std::process::Command::new(&args[0]).args(&args[1..]).status().map(|s| s.code().unwrap_or(1)).unwrap_or(127);
        hub.update(|s| {
            s.power.pending = false;
            if code == 0 {
                s.power.action.clear();
                s.power.error.clear();
                s.power.close = true;
            } else {
                let label = match action.as_str() {
                    "restart" => "restart",
                    "shutdown" => "shut down",
                    "suspend" => "suspend",
                    _ => "restart into Windows",
                };
                s.power.error = match (action.as_str(), code) {
                    ("windows", 3) => "Windows Boot Manager not found in the boot entries.".into(),
                    ("windows", 126 | 127) => "Authentication cancelled. You can try again.".into(),
                    _ => format!("Could not {label} (exit code {code}). You can try again."),
                };
            }
            true
        });
    });
}

fn read() -> Power {
    let Some(conn) = super::system() else { return Power::default() };
    let Some(profile) = super::prop::<String>(conn, DEST, PATH, DEST, "ActiveProfile") else { return Power::default() };
    let profiles: Vec<HashMap<String, OwnedValue>> = super::prop(conn, DEST, PATH, DEST, "Profiles").unwrap_or_default();
    let has_performance = profiles.iter().any(|p| p.get("Profile").and_then(|v| String::try_from(v.try_clone().ok()?).ok()).as_deref() == Some("performance"));
    let degraded = super::prop::<String>(conn, DEST, PATH, DEST, "PerformanceDegraded").unwrap_or_default();
    Power { available: true, profile, has_performance, degraded, ..Default::default() }
}

/// Asks for a profile; the signal brings it back into the state.
pub fn set_profile(profile: &'static str) {
    std::thread::spawn(move || {
        let Some(conn) = super::system() else { return };
        let value = zbus::zvariant::Value::from(profile);
        if let Err(e) = conn.call_method(Some(DEST), PATH, Some("org.freedesktop.DBus.Properties"), "Set", &(DEST, "ActiveProfile", value)) {
            log::warn!("power profile: {e}");
        }
    });
}

pub fn spawn(hub: Arc<Hub>) {
    crate::state::spawn("power", move || {
        let _ = HUB.set(hub.clone());
        update(&hub);
        let Some(conn) = super::system() else { return };
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(DEST)
            .and_then(|b| b.path(PATH))
            .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
            .and_then(|b| b.member("PropertiesChanged"))
            .map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(16)) else { return };
        for _ in iter {
            update(&hub);
        }
    });
}

/// New profile data, keeping the popup's own fields.
fn update(hub: &Hub) {
    let new = read();
    hub.update(|s| {
        let p = &mut s.power;
        let changed = (p.available, &p.profile, p.has_performance, &p.degraded) != (new.available, &new.profile, new.has_performance, &new.degraded);
        p.available = new.available;
        p.profile = new.profile;
        p.has_performance = new.has_performance;
        p.degraded = new.degraded;
        changed
    });
}
