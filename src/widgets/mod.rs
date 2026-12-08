//! One bar: the pills, left to right as in the Quickshell bar, and which of
//! its popups is open. Each widget module draws its pill (and its popup).

pub mod bluetooth;
pub mod calendar;
pub mod cheatsheet;
pub mod clipboard;
pub mod notes;
pub mod buttons;
pub mod clock;
pub mod media;
pub mod mouse;
pub mod network;
pub mod notifications;
pub mod popup;
pub mod sysstats;
pub mod tray;
pub mod updates;
pub mod volume;
pub mod weather;
pub mod workspaces;

use crate::state::PopupKind;
use crate::state::State;
use crate::theme::Theme;
use crate::ui::Cursor;
use egui::Rect;
use egui::Ui;
use std::collections::HashMap;

/// What a pill asked for, handled by the main loop after the frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Open the popup, or close it if open (a click on its pill).
    Toggle(PopupKind),
    /// Open the menu of this tray item ("bus/path"), or close it.
    TrayMenu(String),
}

/// A bar's own state (the shared one is `State`).
pub struct BarView {
    pub monitor: String,
    fonts_set: bool,
    /// Where each pill was drawn last, for its popup.
    pub anchors: HashMap<PopupKind, Rect>,
    /// Hover popups whose pill is under the pointer.
    pub hovering: Option<PopupKind>,
    /// The popup open on this bar (set by the main loop).
    pub open: Option<PopupKind>,
    pub requests: Vec<Request>,
    /// Icon theme lookups, with textures in this bar's egui context.
    pub icons: egui_wayland::icons::Icons,
}

/// What a widget draws with.
pub struct Bar<'a> {
    pub ui: &'a mut Ui,
    pub s: &'a State,
    pub t: Theme,
    pub view: &'a mut BarView,
}

impl Bar<'_> {
    pub fn id(&self, name: &str) -> egui::Id {
        egui::Id::unique(("bar", name))
    }

    pub fn is_open(&self, kind: PopupKind) -> bool {
        self.view.open == Some(kind)
    }

    pub fn toggle(&mut self, kind: PopupKind) {
        self.view.requests.push(Request::Toggle(kind));
    }

    /// Remembers where a popup's pill is.
    pub fn anchor(&mut self, kind: PopupKind, rect: Rect) {
        self.view.anchors.insert(kind, rect);
    }

    /// A hover popup follows its pill's hover.
    pub fn hover(&mut self, kind: PopupKind, hovered: bool) {
        if hovered {
            self.view.hovering = Some(kind);
        }
    }
}

impl BarView {
    pub fn new(monitor: String) -> Self {
        BarView {
            monitor,
            fonts_set: false,
            anchors: HashMap::new(),
            hovering: None,
            open: None,
            requests: Vec::new(),
            icons: egui_wayland::icons::Icons::new(),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, s: &State) {
        if !self.fonts_set {
            ui.ctx().set_fonts(egui_wayland::theme::fonts());
            self.fonts_set = true;
            // The fonts apply from the next pass: draw that one instead.
            ui.ctx().request_discard("fonts");
            return;
        }
        let Some(t) = s.theme else { return };
        self.hovering = None;
        let full = ui.max_rect();
        let center_y = full.center().y;
        let mut bar = Bar { ui, s, t, view: self };

        // Left: clock, network, bluetooth, system resources, weather, mouse.
        let mut left = Cursor { x: full.left() + 12.0, rtl: false, center_y, spacing: 8.0 };
        clock::pill(&mut bar, &mut left);
        network::pill(&mut bar, &mut left);
        bluetooth::pill(&mut bar, &mut left);
        sysstats::pill(&mut bar, &mut left);
        weather::pill(&mut bar, &mut left);
        mouse::pill(&mut bar, &mut left);

        // Center: workspaces.
        workspaces::pill(&mut bar, full.center().x, center_y);

        // Right, from the edge inwards: power, notifications, updates (only
        // when there are), wallpaper, night light, screenshot, clipboard,
        // notes, tray, volume, media.
        let mut right = Cursor { x: full.right() - 12.0, rtl: true, center_y, spacing: 8.0 };
        buttons::power(&mut bar, &mut right);
        notifications::pill(&mut bar, &mut right);
        updates::pill(&mut bar, &mut right);
        buttons::wallpaper(&mut bar, &mut right);
        buttons::nightlight(&mut bar, &mut right);
        buttons::screenshot(&mut bar, &mut right);
        buttons::clipboard(&mut bar, &mut right);
        buttons::notes(&mut bar, &mut right);
        tray::pill(&mut bar, &mut right);
        volume::pill(&mut bar, &mut right);
        media::pill(&mut bar, &mut right);
    }
}
