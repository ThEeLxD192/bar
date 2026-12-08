//! The wallpapers folder: images with their thumbnails (made by
//! wallpaper-list.sh), which one is set, and applying or importing one.

use crate::state::Hub;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;

#[derive(Clone, Default)]
pub struct Wallpaper {
    pub path: String,
    /// Decoded thumbnail, None while missing.
    pub thumb: Option<Arc<egui::ColorImage>>,
}

impl PartialEq for Wallpaper {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.thumb.as_ref().map(Arc::as_ptr) == other.thumb.as_ref().map(Arc::as_ptr)
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Wallpapers {
    pub list: Vec<Wallpaper>,
    pub current: String,
    /// Being applied, and the next one asked meanwhile.
    pub applying: String,
    pub queued: String,
    pub importing: bool,
    pub error: String,
}

pub enum Cmd {
    Refresh,
    Apply(String),
    Import,
    ClearError,
}

static CMD: OnceLock<Sender<Cmd>> = OnceLock::new();

pub fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(cmd);
    }
}

fn folder() -> String {
    format!("{}/Pictures/Wallpapers", super::home())
}

fn state_dir() -> PathBuf {
    super::state_home().join("wallpaper-theme")
}

fn last_line(text: &str) -> String {
    text.trim().lines().last().unwrap_or("").trim_start_matches("ERROR: ").to_owned()
}

fn load_thumb(path: &str) -> Option<Arc<egui::ColorImage>> {
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw())))
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = CMD.set(tx);
    let current_file = state_dir().join("current");
    let read_current = {
        let hub = hub.clone();
        let file = current_file.clone();
        move || {
            let current = std::fs::read_to_string(&file).map(|s| s.trim().to_owned()).unwrap_or_default();
            hub.update(|s| {
                let changed = s.wallpapers.current != current;
                s.wallpapers.current = current;
                changed
            });
        }
    };
    read_current();
    crate::state::spawn("wallpaper-current", move || super::watch_file(&current_file, read_current));

    // Applying and importing run on threads of their own; they report back
    // through the same channel.
    let busy = Arc::new(Mutex::new(()));
    crate::state::spawn("wallpapers", move || {
        let mut thumbs: HashMap<String, Arc<egui::ColorImage>> = HashMap::new();
        for cmd in rx {
            match cmd {
                Cmd::Refresh => {
                    let out = Command::new("bash").arg(super::script("wallpaper-list.sh")).arg(folder()).output();
                    let Ok(out) = out else { continue };
                    let text = String::from_utf8_lossy(&out.stdout);
                    let mut list = Vec::new();
                    let mut seen = HashMap::new();
                    for line in text.lines().filter(|l| !l.is_empty()) {
                        let mut f = line.split('\t');
                        let path = f.next().unwrap_or("").to_owned();
                        let thumb_path = f.next().unwrap_or("").to_owned();
                        let thumb = if thumb_path.is_empty() {
                            None
                        } else if let Some(t) = thumbs.get(&thumb_path) {
                            Some(t.clone())
                        } else {
                            load_thumb(&thumb_path)
                        };
                        if let Some(t) = &thumb {
                            seen.insert(thumb_path, t.clone());
                        }
                        list.push(Wallpaper { path, thumb });
                    }
                    thumbs = seen;
                    hub.update(|s| {
                        let changed = s.wallpapers.list != list;
                        s.wallpapers.list = list;
                        changed
                    });
                }
                Cmd::Apply(path) => {
                    let start = hub.update_with(|s| {
                        s.wallpapers.error.clear();
                        if s.wallpapers.applying.is_empty() {
                            s.wallpapers.applying = path.clone();
                            true
                        } else {
                            s.wallpapers.queued = path.clone();
                            false
                        }
                    });
                    if start {
                        apply(hub.clone(), path);
                    }
                }
                Cmd::Import => {
                    let start = hub.update_with(|s| {
                        let start = !s.wallpapers.importing;
                        if start {
                            s.wallpapers.importing = true;
                            s.wallpapers.error.clear();
                        }
                        start
                    });
                    if start {
                        let hub = hub.clone();
                        let busy = busy.clone();
                        std::thread::spawn(move || {
                            let _guard = busy.lock();
                            let out = Command::new("bash").arg(super::script("import-wallpaper.sh")).arg(folder()).output();
                            let (code, stdout, stderr) = match out {
                                Ok(o) => (o.status.code().unwrap_or(1), String::from_utf8_lossy(&o.stdout).trim().to_owned(), String::from_utf8_lossy(&o.stderr).into_owned()),
                                Err(e) => (1, String::new(), e.to_string()),
                            };
                            hub.update(|s| {
                                s.wallpapers.importing = false;
                                // 3: the file chooser was cancelled.
                                if code != 0 && code != 3 {
                                    let why = last_line(&stderr);
                                    s.wallpapers.error = format!("Import failed: {}", if why.is_empty() { format!("exit code {code}") } else { why });
                                }
                                true
                            });
                            if code == 0 {
                                send(Cmd::Refresh);
                                send(Cmd::Apply(stdout));
                            }
                        });
                    }
                }
                Cmd::ClearError => {
                    hub.update(|s| {
                        let busy = !s.wallpapers.applying.is_empty();
                        let changed = !busy && !s.wallpapers.error.is_empty();
                        if !busy {
                            s.wallpapers.error.clear();
                        }
                        changed
                    });
                }
            }
        }
    });
}

/// Runs set-wallpaper.sh; then the queued one, if any.
fn apply(hub: Arc<Hub>, path: String) {
    std::thread::spawn(move || {
        let out = Command::new("bash").arg(super::script("set-wallpaper.sh")).arg(&path).output();
        let (code, stdout, stderr) = match out {
            Ok(o) => (o.status.code().unwrap_or(1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()),
            Err(e) => (1, String::new(), e.to_string()),
        };
        let next = hub.update_with(|s| {
            let w = &mut s.wallpapers;
            if code == 2 {
                let failed: Vec<&str> = stdout.lines().filter_map(|l| l.strip_prefix("WARN ")).map(|l| l.split(':').next().unwrap_or(l)).collect();
                w.error = format!("Applied, but failed: {} (see apply.log)", failed.join(", "));
            } else if code != 0 {
                let why = last_line(&stderr);
                w.error = if why.is_empty() { format!("Could not apply (exit code {code})") } else { why };
            }
            w.applying.clear();
            std::mem::take(&mut w.queued)
        });
        if !next.is_empty() {
            send(Cmd::Apply(next));
        }
    });
}
