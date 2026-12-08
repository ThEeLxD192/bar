//! GIF recording (scripts/gif-record.sh): its phase, for the screenshot pill
//! and menu. The script prints "recording" and "converting" as it goes;
//! SIGINT stops a recording (the GIF is saved), SIGTERM cancels the start.

use crate::state::Hub;
use std::io::BufRead;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Phase {
    #[default]
    Idle,
    /// Selecting the area or waiting the delay.
    Starting,
    Recording,
    Converting,
}

#[derive(Default, Clone, PartialEq)]
pub struct Gif {
    pub phase: Phase,
    /// Seconds since the recording started.
    pub elapsed: u32,
}

impl Gif {
    pub fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn format_elapsed(&self) -> String {
        format!("{}:{:02}", self.elapsed / 60, self.elapsed % 60)
    }
}

static HUB: OnceLock<Arc<Hub>> = OnceLock::new();
/// The script's process id while it runs.
static PID: Mutex<Option<u32>> = Mutex::new(None);

pub fn init(hub: Arc<Hub>) {
    let _ = HUB.set(hub);
}

/// Starts recording after `delay` seconds: `output` names a monitor, or
/// None to select a region. Called while the popup draws, with the state
/// locked: the work runs on a thread of its own.
pub fn start(delay: f32, output: Option<String>) {
    let Some(hub) = HUB.get().cloned() else { return };
    crate::state::spawn("gif", move || record(hub, delay, output));
}

fn record(hub: Arc<Hub>, delay: f32, output: Option<String>) {
    let started = hub.update_with(|s| {
        if s.gif.busy() {
            return false;
        }
        s.gif = Gif { phase: Phase::Starting, elapsed: 0 };
        true
    });
    if !started {
        return;
    }
    let mut cmd = std::process::Command::new("bash");
    cmd.arg(super::script("gif-record.sh")).arg(format!("{delay}"));
    match &output {
        Some(o) => cmd.args(["output", o]),
        None => cmd.arg("region"),
    };
    cmd.stdout(std::process::Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("gif: {e}");
            hub.update(|s| {
                s.gif = Gif::default();
                true
            });
            return;
        }
    };
    *PID.lock().unwrap() = Some(child.id());
    if let Some(out) = child.stdout.take() {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            let phase = match line.split(' ').next() {
                Some("recording") => Phase::Recording,
                Some("converting") => Phase::Converting,
                _ => continue,
            };
            hub.update(|s| {
                s.gif.phase = phase;
                true
            });
            if phase == Phase::Recording {
                tick(hub.clone());
            }
        }
    }
    let _ = child.wait();
    *PID.lock().unwrap() = None;
    hub.update(|s| {
        s.gif = Gif::default();
        true
    });
}

/// Counts the seconds while recording.
fn tick(hub: Arc<Hub>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let go_on = hub.update_with(|s| {
                if s.gif.phase != Phase::Recording {
                    return false;
                }
                s.gif.elapsed += 1;
                true
            });
            if !go_on {
                break;
            }
        }
    });
}

/// Recording: stops it (the GIF is saved). Starting: cancels it. Called
/// while the bar draws, with the state locked: it reads the state from a
/// thread.
pub fn stop() {
    std::thread::spawn(stop_now);
}

fn stop_now() {
    let Some(hub) = HUB.get() else { return };
    let phase = hub.read().gif.phase;
    let Some(pid) = *PID.lock().unwrap() else { return };
    match phase {
        Phase::Recording => unsafe {
            libc::kill(pid as i32, libc::SIGINT);
        },
        Phase::Starting => {
            super::exec_detached(&["pkill", "-x", "slurp"]);
            unsafe {
                libc::kill(pid as i32, libc::SIGTERM);
            }
        }
        _ => {}
    }
}

/// The keybind: stops a recording, or starts one of a region.
pub fn toggle_region() {
    let recording = HUB.get().is_some_and(|h| h.read().gif.phase == Phase::Recording);
    if recording { stop_now() } else { start(0.0, None) }
}
