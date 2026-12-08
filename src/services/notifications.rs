//! The bar's view of the notifications. The server is the notification
//! daemon (~/Repositories/notifications, `notifctl daemon`): it writes its
//! state (history, do-not-disturb, unread count) to a file, followed here
//! with inotify, and takes commands on its control socket.

use crate::state::Hub;
use crate::state::PopupKind;
use serde::Deserialize;
use std::io::BufRead;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default, Clone, PartialEq)]
pub struct Notifications {
    pub dnd: bool,
    pub unread: u32,
    /// Newest first.
    pub history: Vec<Entry>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub key: u32,
    #[serde(default)]
    pub alive: bool,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub app_icon: String,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub urgency: String,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// Milliseconds since the epoch.
    #[serde(default)]
    pub time: u64,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Action {
    pub identifier: String,
    #[serde(default)]
    pub text: String,
}

impl Entry {
    pub fn has_action(&self, identifier: &str) -> bool {
        self.alive && self.actions.iter().any(|a| a.identifier == identifier)
    }
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    dnd: bool,
    #[serde(default)]
    unread: u32,
    #[serde(default)]
    history: Vec<Entry>,
}

fn state_file() -> PathBuf {
    super::state_home().join("notifications/state.json")
}

fn socket() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("notifications.sock")
}

/// One command to the daemon (`dnd toggle`, `read`, `remove 12`...), off
/// the main thread.
pub fn command(args: &[&str]) {
    let line = args.join("\t");
    crate::state::spawn("notifctl", move || {
        let result = (|| -> std::io::Result<()> {
            let mut stream = std::os::unix::net::UnixStream::connect(socket())?;
            stream.set_read_timeout(Some(Duration::from_secs(3)))?;
            writeln!(stream, "{line}")?;
            let mut reply = String::new();
            std::io::BufReader::new(stream).read_line(&mut reply)?;
            if reply.trim() != "ok" {
                log::warn!("notifctl {line}: {}", reply.trim());
            }
            Ok(())
        })();
        if let Err(e) = result {
            log::warn!("notifctl {line}: {e}");
        }
    });
}

fn load() -> Option<Notifications> {
    let text = std::fs::read_to_string(state_file()).ok()?;
    if text.trim().is_empty() {
        return Some(Notifications::default());
    }
    let f: File = serde_json::from_str(&text).map_err(|e| log::warn!("notifications state: {e}")).ok()?;
    Some(Notifications { dnd: f.dnd, unread: f.unread, history: f.history })
}

/// The history popup opened: what arrived is seen.
pub fn opened(hub: &Hub) {
    if hub.read().notif.unread > 0 {
        command(&["read"]);
    }
}

pub fn spawn(hub: Arc<Hub>) {
    crate::state::spawn("notifications", move || {
        let apply = |hub: &Hub| {
            if let Some(n) = load() {
                let unread = n.unread;
                hub.set(|s| &mut s.notif, n);
                // Arrived while the history is open: already seen.
                if unread > 0 && hub.is_open(PopupKind::Notifications) {
                    command(&["read"]);
                }
            }
        };
        apply(&hub);
        super::watch_file(&state_file(), || apply(&hub));
    });
}
