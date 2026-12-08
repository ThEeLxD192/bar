//! Popups under the pills: the frame (BarPopup.qml) and which widget draws
//! the inside. Each popup is a layer surface of its own, made when it opens
//! and dropped when it closes (main.rs), sized to what it draws.

use crate::state::PopupKind;
use crate::state::State;
use crate::theme;
use crate::theme::Theme;
use egui::Rect;
use egui::Shape;
use egui::Stroke;
use egui::StrokeKind;
use egui::Ui;
use egui::UiBuilder;
use egui::vec2;

/// Shown while the pointer is on the pill or the popup (no click needed).
pub fn is_hover(kind: PopupKind) -> bool {
    matches!(kind, PopupKind::Network | PopupKind::SysStats | PopupKind::Weather)
}

/// For `--snapshot-popup`: a popup by its name ("network").
pub fn kind_from_name(name: &str) -> Option<PopupKind> {
    use PopupKind::*;
    let all = [
        Calendar, Network, Bluetooth, SysStats, Weather, Media, Volume, Notes, Clipboard, Screenshot, NightLight, Wallpaper,
        Notifications, Power, TrayMenu, Updates,
    ];
    all.into_iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(name))
}

/// Width of each popup (implicitWidth in the QML popups).
pub fn width(kind: PopupKind) -> f32 {
    match kind {
        PopupKind::Network => 290.0,
        PopupKind::SysStats => 260.0,
        PopupKind::Weather => 330.0,
        PopupKind::Media => 320.0,
        PopupKind::NightLight => 240.0,
        PopupKind::Power => 196.0,
        PopupKind::Screenshot => 220.0,
        PopupKind::Clipboard => 380.0,
        PopupKind::Notes => 340.0,
        PopupKind::Calendar => 260.0,
        PopupKind::TrayMenu => 200.0,
        PopupKind::Notifications => 340.0,
        PopupKind::Wallpaper => super::buttons::wallpaper_width(),
        PopupKind::Bluetooth => 280.0,
        PopupKind::Volume => 250.0,
        PopupKind::Updates => 280.0,
    }
}

/// Gap between the frame and the inside.
pub fn padding(kind: PopupKind) -> f32 {
    if kind == PopupKind::TrayMenu { 6.0 } else { theme::POPUP_PADDING }
}

/// A change to the shared state, made after the frame.
pub type Change = Box<dyn FnOnce(&mut State) + Send>;

/// A popup's own state; it lives while the popup is open.
pub struct PopupView {
    pub kind: PopupKind,
    pub monitor: String,
    fonts_set: bool,
    pub icons: egui_wayland::icons::Icons,
    /// Height the inside took last frame (with the padding): the surface
    /// follows it.
    pub content_height: f32,
    /// The tallest it may be (down to the screen's edge); longer content
    /// scrolls.
    pub max_height: f32,
    /// Width the inside asks for (a tray menu, sized to its labels).
    pub want_width: Option<f32>,
    /// The popup asks to be closed (an action done).
    pub close: bool,
    /// Changes to the shared state, made after the frame (the state is
    /// locked while it draws).
    pub changes: Vec<Change>,
}

/// What a popup's inside draws with.
pub struct Popup<'a> {
    pub ui: &'a mut Ui,
    pub s: &'a State,
    pub t: Theme,
    pub view: &'a mut PopupView,
}

impl Popup<'_> {
    pub fn close(&mut self) {
        self.view.close = true;
    }
}

impl PopupView {
    pub fn new(kind: PopupKind, monitor: String) -> Self {
        PopupView {
            kind,
            monitor,
            fonts_set: false,
            icons: egui_wayland::icons::Icons::new(),
            content_height: 0.0,
            want_width: None,
            max_height: 900.0,
            close: false,
            changes: Vec::new(),
        }
    }

    pub fn change(&mut self, f: impl FnOnce(&mut State) + Send + 'static) {
        self.changes.push(Box::new(f));
    }

    pub fn set_power_action(&mut self, action: &str) {
        let action = action.to_owned();
        self.change(move |s| {
            s.power.action = action;
            s.power.error.clear();
        });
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
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close = true;
        }
        let full = ui.max_rect();
        let pad = padding(self.kind);
        // The frame is drawn after the inside, at the inside's size: a frame
        // shorter than the surface leaves the rest transparent until the
        // surface follows.
        let frame = ui.painter().add(Shape::Noop);
        let inner = Rect::from_min_size(full.min + vec2(pad, pad), vec2(full.width() - 2.0 * pad, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.style_mut().spacing.item_spacing = vec2(0.0, 0.0);
        child.set_width(inner.width());
        let kind = self.kind;
        {
            let mut p = Popup { ui: &mut child, s, t, view: self };
            match kind {
                PopupKind::Network => super::network::popup(&mut p),
                PopupKind::SysStats => super::sysstats::popup(&mut p),
                PopupKind::Weather => super::weather::popup(&mut p),
                PopupKind::Bluetooth => super::bluetooth::popup(&mut p),
                PopupKind::Volume => super::volume::popup(&mut p),
                PopupKind::Media => super::media::popup(&mut p),
                PopupKind::NightLight => super::buttons::nightlight_popup(&mut p),
                PopupKind::Power => super::buttons::power_popup(&mut p),
                PopupKind::Notifications => super::notifications::popup(&mut p),
                PopupKind::Wallpaper => super::buttons::wallpaper_popup(&mut p),
                PopupKind::Screenshot => super::buttons::screenshot_popup(&mut p),
                PopupKind::Clipboard => super::clipboard::popup(&mut p),
                PopupKind::Notes => super::notes::popup(&mut p),
                PopupKind::Calendar => super::calendar::popup(&mut p),
                PopupKind::TrayMenu => super::tray::menu_popup(&mut p),
                PopupKind::Updates => super::updates::popup(&mut p),
            }
        }
        let used = child.min_rect();
        let height = (used.bottom() - full.top() + pad).ceil();
        self.content_height = height;
        let rect = Rect::from_min_size(full.min, vec2(full.width(), height.min(full.height())));
        ui.painter().set(
            frame,
            egui::epaint::RectShape::new(rect, theme::POPUP_RADIUS, t.bg_popup(), Stroke::new(1.0, t.border_popup()), StrokeKind::Inside),
        );
    }
}

/// A full-width 1 px line (the popups' separators).
pub fn separator(p: &mut Popup) {
    let (rect, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 1.0), egui::Sense::hover());
    p.ui.painter().rect_filled(rect, 0.0, p.t.separator());
}

/// Vertical room.
pub fn space(p: &mut Popup, height: f32) {
    p.ui.add_space(height);
}
