//! What the bars show, in one place. Services (threads following D-Bus,
//! Hyprland's socket, files) write it through `Hub::update`, which wakes the
//! main loop to draw again only when something they changed is different.

use crate::services;
use crate::theme::Theme;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::mpsc::Sender;

pub enum LoopEvent {
    Wayland(egui_wayland::DispatchToken),
    /// The state changed: draw again.
    Changed,
    /// A request from `bar <command>` (the IPC socket).
    Ipc(Vec<String>, Sender<String>),
    /// The pointer left a hover popup (or its pill) a moment ago.
    HoverTimeout,
    /// The compositor cleared a popup's focus grab: a click outside it.
    GrabCleared(u64),
}

/// Popups by kind; per bar there is at most one of each, and one open.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PopupKind {
    Calendar,
    Network,
    Bluetooth,
    SysStats,
    Weather,
    Media,
    Volume,
    Notes,
    Clipboard,
    Screenshot,
    NightLight,
    Wallpaper,
    Notifications,
    Power,
    TrayMenu,
    Updates,
}

#[derive(Default)]
pub struct State {
    pub theme: Option<Theme>,
    /// The wallpaper palette file changed: fade to its colors.
    pub palette_changed: bool,
    pub hypr: services::hyprland::Hypr,
    pub stats: services::sysstats::Stats,
    pub net: services::network::Net,
    pub bt: services::bluetooth::Bluetooth,
    pub weather: services::weather::Weather,
    pub mouse: services::mouse::MouseBattery,
    pub notif: services::notifications::Notifications,
    pub night: services::nightlight::NightLight,
    pub power: services::power::Power,
    pub wallpapers: services::wallpapers::Wallpapers,
    pub clipboard: services::clipboard::Clipboard,
    pub notes: services::notes::Notes,
    pub reminders: services::reminders::Reminders,
    pub tray_menu: Option<services::dbusmenu::Menu>,
    /// The last tray menu asked for could not be read (the app did not
    /// answer, or has no menu).
    pub tray_menu_failed: bool,
    pub cheatsheet: services::cheatsheet::Cheatsheet,
    pub media: services::media::Media,
    pub audio: services::audio::Audio,
    pub tray: services::tray::Tray,
    pub gif: services::gif::Gif,
    pub updates: services::updates::Updates,
    /// Popups open on any bar: services poll what only a popup shows while
    /// it is open (Quickshell's ServiceViewer).
    pub open_popups: HashSet<PopupKind>,
}

pub struct Hub {
    state: Mutex<State>,
    tx: Sender<LoopEvent>,
}

impl Hub {
    pub fn new(tx: Sender<LoopEvent>) -> Arc<Hub> {
        Arc::new(Hub { state: Mutex::new(State::default()), tx })
    }

    pub fn read(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the state; the bars draw again if `f` says it changed
    /// something (returns true).
    pub fn update(&self, f: impl FnOnce(&mut State) -> bool) {
        let changed = f(&mut self.read());
        if changed {
            self.redraw();
        }
    }

    /// Changes the state and wakes the bars, returning what `f` returns.
    pub fn update_with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = f(&mut self.read());
        self.redraw();
        r
    }

    /// Sets a field to a new value, waking the bars only if it differs.
    pub fn set<T: PartialEq>(&self, field: impl FnOnce(&mut State) -> &mut T, value: T) {
        self.update(|s| {
            let slot = field(s);
            if *slot == value {
                return false;
            }
            *slot = value;
            true
        });
    }

    pub fn redraw(&self) {
        let _ = self.tx.send(LoopEvent::Changed);
    }

    pub fn send(&self, event: LoopEvent) {
        let _ = self.tx.send(event);
    }

    pub fn is_open(&self, kind: PopupKind) -> bool {
        self.read().open_popups.contains(&kind)
    }
}

/// A thread with a name (they show in `top -H`) and a small stack.
pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name(name.into())
        .stack_size(512 * 1024)
        .spawn(f)
        .expect("thread");
}
