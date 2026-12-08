//! Clipboard history (cliphist): read while the popup is open; copying an
//! entry back, deleting one or all.

use crate::state::Hub;
use std::process::Command;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;

#[derive(Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub text: String,
    pub is_image: bool,
}

#[derive(Clone, Default, PartialEq)]
pub struct Clipboard {
    pub entries: Vec<Entry>,
    pub loaded: bool,
}

pub enum Cmd {
    Refresh,
    Copy(String),
    Remove(String),
    Wipe,
}

static CMD: OnceLock<Sender<Cmd>> = OnceLock::new();

pub fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(cmd);
    }
}

/// "[[ binary data 12 KiB png 300x200 ]]" → "Image · png 300x200 · 12 KiB".
fn describe(preview: &str) -> (String, bool) {
    if let Some(inner) = preview.strip_prefix("[[ binary data ").and_then(|s| s.strip_suffix(" ]]")) {
        let words: Vec<&str> = inner.split(' ').collect();
        if words.len() >= 3 {
            let n = words.len();
            let size = words[..n - 2].join(" ");
            return (format!("Image · {} {} · {size}", words[n - 2], words[n - 1]), true);
        }
    }
    (preview.to_owned(), false)
}

fn list() -> Vec<Entry> {
    let Ok(out) = Command::new("cliphist").arg("list").output() else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|line| {
            let (id, preview) = line.split_once('\t').unwrap_or((line, ""));
            let (text, is_image) = describe(preview);
            Entry { id: id.to_owned(), text, is_image }
        })
        .collect()
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = CMD.set(tx);
    crate::state::spawn("clipboard", move || {
        for cmd in rx {
            match cmd {
                Cmd::Refresh => {}
                Cmd::Copy(id) => {
                    super::exec_detached(&["sh", "-c", "cliphist decode \"$1\" | wl-copy", "sh", &id]);
                    continue;
                }
                Cmd::Remove(id) => {
                    hub.update(|s| {
                        s.clipboard.entries.retain(|e| e.id != id);
                        true
                    });
                    let _ = Command::new("sh").args(["-c", "printf '%s\\t\\n' \"$1\" | cliphist delete", "sh", &id]).status();
                }
                Cmd::Wipe => {
                    hub.update(|s| {
                        s.clipboard.entries.clear();
                        true
                    });
                    let _ = Command::new("cliphist").arg("wipe").status();
                }
            }
            let entries = list();
            hub.update(|s| {
                let changed = !s.clipboard.loaded || s.clipboard.entries != entries;
                s.clipboard = Clipboard { entries, loaded: true };
                changed
            });
        }
    });
}
