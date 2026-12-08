//! Sticky notes (`stickynotes`, its own app): the list for the popup, read
//! while it is open, and opening or making notes.

use crate::state::Hub;
use serde::Deserialize;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;

#[derive(Clone, PartialEq, Deserialize)]
pub struct Note {
    pub id: serde_json::Value,
    #[serde(default)]
    pub title: String,
    /// Seconds since the epoch.
    #[serde(default)]
    pub modified: f64,
}

#[derive(Clone, Default, PartialEq)]
pub struct Notes {
    pub entries: Vec<Note>,
    pub loaded: bool,
    pub error: String,
}

static REFRESH: OnceLock<Sender<()>> = OnceLock::new();

pub fn refresh() {
    if let Some(tx) = REFRESH.get() {
        let _ = tx.send(());
    }
}

pub fn run(args: &[&str]) {
    let mut all = vec!["stickynotes"];
    all.extend_from_slice(args);
    super::exec_detached(&all);
}

pub fn open(note: &Note) {
    let id = match &note.id {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    run(&["open", &id]);
}

/// "just now", "5 min ago", "yesterday", "3 Dec 2026".
pub fn ago(seconds: f64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let diff = (now - seconds).max(0.0) as u64;
    match diff {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", diff / 60),
        3600..86400 => format!("{} h ago", diff / 3600),
        86400..172800 => "yesterday".into(),
        172800..604800 => format!("{} days ago", diff / 86400),
        _ => chrono::DateTime::from_timestamp(seconds as i64, 0)
            .map(|d| d.with_timezone(&chrono::Local).format("%-d %b %Y").to_string())
            .unwrap_or_default(),
    }
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = REFRESH.set(tx);
    crate::state::spawn("notes", move || {
        for () in rx {
            let out = std::process::Command::new("stickynotes").args(["list", "--json"]).output();
            let notes = match out {
                Ok(o) if o.status.success() => match serde_json::from_slice::<Vec<Note>>(&o.stdout) {
                    Ok(entries) => Notes { entries, loaded: true, error: String::new() },
                    Err(_) => Notes { entries: Vec::new(), loaded: true, error: "Could not read the note list".into() },
                },
                Ok(o) => Notes {
                    entries: Vec::new(),
                    loaded: true,
                    error: format!("stickynotes list failed ({}). Is it in ~/.local/bin?", o.status.code().unwrap_or(-1)),
                },
                Err(_) => Notes { entries: Vec::new(), loaded: true, error: "stickynotes not found. Is it in ~/.local/bin?".into() },
            };
            hub.set(|s| &mut s.notes, notes);
        }
    });
}
