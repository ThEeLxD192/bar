//! Keyboard shortcuts for the cheatsheet, from `hyprctl binds -j`, grouped
//! as in Cheatsheet.qml.

use crate::state::Hub;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    /// Modifier and key chips.
    pub chips: Vec<String>,
    pub text: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Cheatsheet {
    pub sections: Vec<Section>,
    pub error: String,
}

#[derive(Deserialize)]
struct Bind {
    #[serde(default)]
    modmask: u32,
    #[serde(default)]
    submap: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    has_description: bool,
    #[serde(default)]
    description: String,
    #[serde(default)]
    dispatcher: String,
}

const ORDER: [&str; 5] = ["Apps & tools", "Windows", "Workspaces", "Media", "Other"];

fn mod_names(mask: u32) -> Vec<String> {
    [(64, "Super"), (4, "Ctrl"), (8, "Alt"), (1, "Shift")].iter().filter(|(bit, _)| mask & bit != 0).map(|(_, n)| n.to_string()).collect()
}

fn key_label(key: &str) -> String {
    let fixed = match key {
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "slash" => "/",
        "space" => "Space",
        "return" => "Enter",
        "escape" => "Esc",
        "tab" => "Tab",
        "mouse:272" => "Left click",
        "mouse:273" => "Right click",
        "mouse:274" => "Middle click",
        "XF86AudioRaiseVolume" => "Vol +",
        "XF86AudioLowerVolume" => "Vol −",
        "XF86AudioMute" => "Mute",
        "XF86AudioMicMute" => "Mic mute",
        "XF86AudioNext" => "Next",
        "XF86AudioPrev" => "Prev",
        "XF86AudioPlay" => "Play",
        "XF86AudioPause" => "Pause",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.into();
    }
    if let Some(rest) = key.strip_prefix("XF86") {
        return rest.into();
    }
    if key.chars().count() == 1 { key.to_uppercase() } else { key.into() }
}

fn merged_keys(keys: &[String]) -> Vec<String> {
    let digit = |k: &String| k.len() == 1 && k.chars().all(|c| c.is_ascii_digit());
    if keys.len() >= 3 && keys.iter().all(digit) {
        return vec![format!("{} – {}", keys[0], keys[keys.len() - 1])];
    }
    if keys.len() == 4 && ["left", "up", "right", "down"].iter().all(|a| keys.iter().any(|k| k == a)) {
        return vec!["← ↑ → ↓".into()];
    }
    keys.iter().map(|k| key_label(k)).collect()
}

fn section_of(b: &Bind, dispatcher: &str) -> &'static str {
    if b.key.starts_with("XF86") {
        return "Media";
    }
    if dispatcher == "exec_cmd" {
        return "Apps & tools";
    }
    if b.description.to_lowercase().contains("workspace") || (b.key.len() == 1 && b.key.chars().all(|c| c.is_ascii_digit())) {
        return "Workspaces";
    }
    if ["close", "float", "fullscreen", "pseudo", "layout", "move", "resize", "drag", "focus"].contains(&dispatcher) {
        return "Windows";
    }
    "Other"
}

/// One section's binds: (modmask, text) → keys.
type SectionBinds = Vec<(u32, String, Vec<String>)>;

fn build(binds: Vec<Bind>) -> Vec<Section> {
    // Per section: (modmask, text) → keys, in order of appearance.
    let mut by_section: Vec<(&str, SectionBinds)> = ORDER.iter().map(|t| (*t, Vec::new())).collect();
    for b in binds.iter().filter(|b| b.submap.is_empty()) {
        let dispatcher = b.dispatcher.strip_prefix("HL.Dispatcher(").and_then(|d| d.strip_suffix(')')).unwrap_or(&b.dispatcher).to_owned();
        let text = if b.has_description && !b.description.is_empty() { b.description.clone() } else { dispatcher.clone() };
        let section = section_of(b, &dispatcher);
        let rows = &mut by_section.iter_mut().find(|(t, _)| *t == section).unwrap().1;
        match rows.iter_mut().find(|(m, t, _)| *m == b.modmask && *t == text) {
            Some(row) => {
                if !row.2.contains(&b.key) {
                    row.2.push(b.key.clone());
                }
            }
            None => rows.push((b.modmask, text, vec![b.key.clone()])),
        }
    }
    by_section
        .into_iter()
        .filter(|(_, rows)| !rows.is_empty())
        .map(|(title, rows)| Section {
            title: title.into(),
            rows: rows
                .into_iter()
                .map(|(mask, text, keys)| {
                    let mut chips = mod_names(mask);
                    chips.extend(merged_keys(&keys));
                    Row { chips, text }
                })
                .collect(),
        })
        .collect()
}

/// Reads the binds again (the cheatsheet opens with what Hyprland has now).
pub fn load(hub: Arc<Hub>) {
    crate::state::spawn("cheatsheet", move || {
        let out = std::process::Command::new("hyprctl").args(["binds", "-j"]).output();
        let sheet = match out.ok().and_then(|o| serde_json::from_slice::<Vec<Bind>>(&o.stdout).ok()) {
            Some(binds) => Cheatsheet { sections: build(binds), error: String::new() },
            None => Cheatsheet { sections: Vec::new(), error: "Could not read the shortcuts from Hyprland.".into() },
        };
        hub.set(|s| &mut s.cheatsheet, sheet);
    });
}
