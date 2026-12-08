//! Workspaces and monitors from Hyprland's IPC: the event socket says when
//! something changed, the request socket says what is there now.

use crate::state::Hub;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default, Clone, PartialEq)]
pub struct Hypr {
    /// Monitor name -> id of the workspace it shows.
    pub active: HashMap<String, i32>,
    pub focused_monitor: String,
    /// Workspaces with windows.
    pub occupied: HashSet<i32>,
}

fn dir() -> PathBuf {
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_default();
    PathBuf::from(runtime).join("hypr").join(sig)
}

/// One request to Hyprland (`j/monitors`, `dispatch ...`), its answer.
pub fn request(cmd: &str) -> std::io::Result<String> {
    let mut stream = UnixStream::connect(dir().join(".socket.sock"))?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(cmd.as_bytes())?;
    let mut out = String::new();
    stream.read_to_string(&mut out)?;
    Ok(out)
}

fn json(cmd: &str) -> serde_json::Value {
    request(cmd).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// A dispatcher, in the Lua config's syntax: `hl.dsp.focus({ workspace = 3 })`.
pub fn dispatch(what: &str) {
    let what = what.to_owned();
    crate::state::spawn("hypr-dispatch", move || {
        if let Err(e) = request(&format!("dispatch {what}")) {
            log::warn!("hyprland dispatch: {e}");
        }
    });
}

pub fn focus_workspace(id: i32) {
    dispatch(&format!("hl.dsp.focus({{ workspace = {id} }})"));
}

fn read() -> Hypr {
    let monitors = json("j/monitors");
    let workspaces = json("j/workspaces");
    let mut hypr = Hypr::default();
    for m in monitors.as_array().into_iter().flatten() {
        let name = m["name"].as_str().unwrap_or_default().to_owned();
        if m["focused"].as_bool() == Some(true) {
            hypr.focused_monitor = name.clone();
        }
        hypr.active.insert(name, m["activeWorkspace"]["id"].as_i64().unwrap_or(0) as i32);
    }
    hypr.occupied = workspaces
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["windows"].as_i64().unwrap_or(0) > 0)
        .filter_map(|w| w["id"].as_i64().map(|i| i as i32))
        .collect();
    hypr
}

pub fn spawn(hub: Arc<Hub>) {
    crate::state::spawn("hyprland", move || {
        loop {
            hub.set(|s| &mut s.hypr, read());
            let Ok(stream) = UnixStream::connect(dir().join(".socket2.sock")) else {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            };
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                let event = line.split(">>").next().unwrap_or_default();
                let relevant = matches!(
                    event,
                    "workspacev2" | "focusedmonv2" | "createworkspacev2" | "destroyworkspacev2" | "moveworkspacev2"
                        | "openwindow" | "closewindow" | "movewindowv2" | "monitoradded" | "monitorremoved" | "monitoraddedv2" | "monitorremovedv2"
                        | "renameworkspace"
                );
                if relevant {
                    hub.set(|s| &mut s.hypr, read());
                }
            }
            // The socket closed (Hyprland restarting): a pause, so a socket
            // that accepts and drops at once can't spin this loop.
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}
