//! The square icon pills on the right: notes, clipboard, screenshot (a stop
//! button while a GIF records), night light, wallpaper and power.

use super::Bar;
use crate::services::gif::Phase;
use crate::state::PopupKind;
use crate::ui;
use crate::ui::Cursor;
use crate::theme;
use crate::services::nightlight as nl;

/// Lit with the accent while its popup is open or the pointer is on it.
fn toggle_button(b: &mut Bar, c: &mut Cursor, kind: PopupKind, name: &str, icon: &str) {
    let t = b.t;
    let open = b.is_open(kind);
    let color = if open { t.active_accent() } else { t.text_muted() };
    let resp = ui::icon_pill(c, b.ui, &t, b.id(name), icon, color, t.active_accent());
    b.anchor(kind, resp.rect);
    if resp.clicked() {
        b.toggle(kind);
    }
}

pub fn notes(b: &mut Bar, c: &mut Cursor) {
    toggle_button(b, c, PopupKind::Notes, "notes", "󱇗");
}

pub fn clipboard(b: &mut Bar, c: &mut Cursor) {
    toggle_button(b, c, PopupKind::Clipboard, "clipboard", "󰅌");
}

pub fn wallpaper(b: &mut Bar, c: &mut Cursor) {
    toggle_button(b, c, PopupKind::Wallpaper, "wallpaper", "󰋩");
}

pub fn screenshot(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let phase = b.s.gif.phase;
    let recording = phase == Phase::Recording;
    let icon = match phase {
        Phase::Recording => "󰑊",
        Phase::Converting => "󰔟",
        _ => "󰄀",
    };
    let (color, hover) = if recording {
        (t.red, t.red)
    } else if b.is_open(PopupKind::Screenshot) {
        (t.active_accent(), t.active_accent())
    } else {
        (t.text_muted(), t.active_accent())
    };
    // Blinks while recording (0.45-1 opacity, 1.4 s a cycle).
    let color = if recording {
        ui::animate(b.ui);
        let phase = (ui::time(b.ui) % 1.4 / 0.7) as f32;
        let k = if phase < 1.0 { ui::ease_in_out_quad(phase) } else { 1.0 - ui::ease_in_out_quad(phase - 1.0) };
        crate::theme::alpha(color, 1.0 - 0.55 * k)
    } else {
        color
    };
    let resp = ui::icon_pill(c, b.ui, &t, b.id("screenshot"), icon, color, if recording { color } else { hover });
    b.anchor(PopupKind::Screenshot, resp.rect);
    if resp.clicked() {
        if recording {
            crate::services::gif::stop();
        } else {
            b.toggle(PopupKind::Screenshot);
        }
    }
}

pub fn nightlight(b: &mut Bar, c: &mut Cursor) {
    use crate::services::nightlight;
    let t = b.t;
    let n = &b.s.night;
    let (icon, color, hover) = if n.active {
        ("󰖔", t.yellow, t.yellow)
    } else if b.is_open(PopupKind::NightLight) {
        ("󰖙", t.active_accent(), t.active_accent())
    } else {
        ("󰖙", t.text_muted(), t.active_accent())
    };
    let (active, temperature) = (n.active, n.temperature);
    let resp = ui::icon_pill(c, b.ui, &t, b.id("nightlight"), icon, color, hover);
    b.anchor(PopupKind::NightLight, resp.rect);
    if resp.clicked() {
        b.toggle(PopupKind::NightLight);
    }
    // The wheel changes the temperature while it is on; up = warmer.
    if active && resp.hovered() {
        let scroll = ui::wheel(b.ui);
        if scroll != 0.0 {
            let step = nightlight::TEMP_STEP * 2 * scroll.signum() as i32;
            nightlight::send(nightlight::Cmd::Temperature(temperature - step));
        }
    }
}

pub fn power(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let resp = ui::icon_pill(c, b.ui, &t, b.id("power"), "󰐥", t.text_muted(), t.red);
    b.anchor(PopupKind::Power, resp.rect);
    if resp.clicked() {
        b.toggle(PopupKind::Power);
    }
}

/// "On at  ‹ 20:00 ›": arrows or the wheel ask for ±15 minutes.
fn time_stepper(p: &mut super::popup::Popup, id: egui::Id, label: &str, time: &str, editable: bool) -> Option<i32> {
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    let k = if editable { 1.0 } else { 0.5 };
    let (rect, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 22.0), egui::Sense::hover());
    let y = rect.center().y;
    let label = ui::galley(p.ui, label, theme::font(theme::FONT_SMALL), t.text_muted());
    p.ui.painter().galley(pos2(rect.left(), y - label.size().y / 2.0), label, theme::alpha(t.text_muted(), k));
    let right = egui::Rect::from_min_size(pos2(rect.right() - 20.0, y - 10.0), vec2(20.0, 20.0));
    let field = egui::Rect::from_min_size(pos2(right.left() - 4.0 - 52.0, y - 11.0), vec2(52.0, 22.0));
    let left = egui::Rect::from_min_size(pos2(field.left() - 4.0 - 20.0, y - 10.0), vec2(20.0, 20.0));
    let mut out = None;
    for (r, icon, step) in [(left, "󰅁", -15), (right, "󰅂", 15)] {
        let resp = p.ui.interact(r, id.with(step), if editable { egui::Sense::click() } else { egui::Sense::hover() });
        let hovered = editable && resp.hovered();
        if hovered {
            p.ui.painter().rect_filled(r, 4.0, t.bg_hover());
            resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        ui::text_centered(p.ui.painter(), r.center(), icon, theme::font(theme::FONT_SMALL), theme::alpha(if hovered { t.active_accent() } else { t.text_muted() }, k));
        if editable && resp.clicked() {
            out = Some(step);
        }
    }
    let resp = p.ui.interact(field, id.with("field"), egui::Sense::hover());
    let hot = editable && resp.hovered();
    p.ui.painter().rect_filled(field, 4.0, theme::alpha(if hot { t.bg_hover_strong() } else { t.bg_hover() }, k));
    ui::text_centered(p.ui.painter(), field.center(), time, theme::bold(theme::FONT_SMALL), theme::alpha(t.text_primary(), k));
    if hot {
        let w = ui::wheel(p.ui);
        if w != 0.0 {
            out = Some(if w > 0.0 { 15 } else { -15 });
        }
    }
    out
}

/// Click popup: switch, temperature, and the on/off schedule.
pub fn nightlight_popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::ui::Part;
    use nl::Cmd;
    let t = p.t;
    let n = p.s.night.clone();
    let left = vec![
        Part::text(p.ui, if n.active { "󰖔" } else { "󰖙" }, theme::font(theme::ICON_LARGE), if n.active { t.yellow } else { t.text_muted() }),
        Part::Gap(8.0),
        Part::text(p.ui, "Night light", theme::bold(theme::FONT_NORMAL), t.text_primary()),
    ];
    if ui::switch_line(p.ui, &t, left, n.active, n.pending, t.yellow) {
        nl::send(Cmd::SetActive(!n.active));
    }
    space(p, 10.0);
    separator(p);
    space(p, 10.0);
    ui::spread(
        p.ui,
        vec![Part::text(p.ui, "Temperature", theme::bold(theme::FONT_SMALL), t.text_muted())],
        vec![Part::text(p.ui, format!("{} K", n.temperature), theme::font(theme::FONT_SMALL), t.text_primary())],
    );
    space(p, 12.0);
    let range = (nl::MAX_TEMP - nl::MIN_TEMP) as f32;
    let value = (n.temperature - nl::MIN_TEMP) as f32 / range;
    let (track, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), 6.0), egui::Sense::hover());
    let id = p.ui.scope_id().with("nightlight-temp");
    if let Some(v) = ui::slider(p.ui, id, track, 16.0, value, t.separator(), if n.active { t.yellow } else { t.text_disabled() }) {
        nl::send(Cmd::Temperature(nl::MIN_TEMP + (v * range).round() as i32));
    }
    space(p, 12.0);
    ui::spread(
        p.ui,
        vec![Part::text(p.ui, "Warm", theme::font(theme::FONT_CAPTION), t.text_disabled())],
        vec![Part::text(p.ui, "Cool", theme::font(theme::FONT_CAPTION), t.text_disabled())],
    );
    space(p, 10.0);
    separator(p);
    space(p, 10.0);
    let left = vec![Part::text(p.ui, "Schedule", theme::bold(theme::FONT_SMALL), t.text_muted())];
    if ui::switch_line(p.ui, &t, left, n.schedule_enabled, n.schedule_pending, t.yellow) {
        nl::send(Cmd::ScheduleEnabled(!n.schedule_enabled));
    }
    if !n.schedule_on.is_empty() {
        space(p, 10.0);
        if let Some(m) = time_stepper(p, id.with("on"), "On at", &n.schedule_on, n.schedule_enabled) {
            let mut next = nl::shift_time(&n.schedule_on, m);
            if next == n.schedule_off {
                next = nl::shift_time(&next, m);
            }
            nl::send(Cmd::Schedule(next, n.schedule_off.clone()));
        }
    }
    if !n.schedule_off.is_empty() {
        space(p, 10.0);
        if let Some(m) = time_stepper(p, id.with("off"), "Off at", &n.schedule_off, n.schedule_enabled) {
            let mut next = nl::shift_time(&n.schedule_off, m);
            if next == n.schedule_on {
                next = nl::shift_time(&next, m);
            }
            nl::send(Cmd::Schedule(n.schedule_on.clone(), next));
        }
    }
    space(p, 10.0);
    let (text, color) = if !n.schedule_error.is_empty() {
        (n.schedule_error.as_str(), t.red)
    } else if n.schedule_enabled {
        ("The switch above overrides it until the next change.", t.text_disabled())
    } else {
        ("Off: the night light only changes by hand.", t.text_disabled())
    };
    ui::paragraph(p.ui, text, theme::font(theme::FONT_CAPTION), color);
}

/// MenuItem.qml: icon, title and subtitle; returns true when clicked.
fn menu_item(p: &mut super::popup::Popup, icon: &str, icon_color: egui::Color32, title: &str, subtitle: &str) -> bool {
    use egui::pos2;
    let t = p.t;
    let (rect, resp) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), 38.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = ui::fade(p.ui, resp.id.with("bg"), resp.hovered(), egui::Color32::TRANSPARENT, t.bg_hover(), 0.1);
    p.ui.painter().rect_filled(rect, 6.0, bg);
    let y = rect.center().y;
    let icon = ui::galley(p.ui, icon, theme::font(theme::FONT_LARGE), icon_color);
    let iw = ui::width(&icon);
    p.ui.painter().galley(pos2(rect.left() + 10.0, y - icon.size().y / 2.0), icon, icon_color);
    let title = ui::galley(p.ui, title, theme::bold(theme::FONT_NORMAL), t.text_primary());
    let sub = ui::galley(p.ui, subtitle, theme::font(theme::FONT_CAPTION), t.text_muted());
    let h = title.size().y + 2.0 + sub.size().y;
    let x = rect.left() + 10.0 + iw + 10.0;
    let th = title.size().y;
    p.ui.painter().galley(pos2(x, y - h / 2.0), title, t.text_primary());
    p.ui.painter().galley(pos2(x, y - h / 2.0 + th + 2.0), sub, t.text_muted());
    resp.clicked()
}

/// A wide filled button (Yes / No); returns true when clicked.
pub(super) fn wide_button(p: &mut super::popup::Popup, rect: egui::Rect, id: egui::Id, label: &str, fg: egui::Color32, bg: egui::Color32, hover_bg: egui::Color32, enabled: bool) -> bool {
    let resp = p.ui.interact(rect, id, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let hovered = resp.hovered();
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    let c = ui::fade(p.ui, id.with("bg"), hovered, bg, hover_bg, 0.1);
    p.ui.painter().rect_filled(rect, 6.0, c);
    ui::text_centered(p.ui.painter(), rect.center(), label, theme::bold(theme::FONT_NORMAL), fg);
    enabled && resp.clicked()
}

/// Click popup: power profile, then lock, suspend, restart... each asking
/// first.
pub fn power_popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::services::power;
    use crate::ui::Part;
    let t = p.t;
    let pw = p.s.power.clone();
    if pw.close {
        p.close();
    }
    if pw.action.is_empty() {
        if pw.available {
            let label = match pw.profile.as_str() {
                "power-saver" => "PowerSaver",
                "performance" => "Performance",
                _ => "Balanced",
            };
            let mut inner = p.ui.new_child(egui::UiBuilder::new().max_rect(p.ui.available_rect_before_wrap().shrink2(egui::vec2(2.0, 0.0))));
            inner.style_mut().spacing.item_spacing = egui::vec2(0.0, 0.0);
            let left = vec![Part::text(&inner, "Power profile", theme::bold(theme::FONT_SMALL), t.text_muted())];
            let right = vec![Part::text(&inner, label, theme::font(theme::FONT_SMALL), t.text_primary())];
            ui::spread(&mut inner, left, right);
            inner.add_space(6.0);
            let mut profiles = vec![("power-saver", "󰌪", t.green), ("balanced", "󰗑", t.blue)];
            if pw.has_performance {
                profiles.push(("performance", "󰓅", t.red));
            }
            let (row, _) = inner.allocate_exact_size(egui::vec2(inner.available_width(), 28.0), egui::Sense::hover());
            let n = profiles.len() as f32;
            let w = (row.width() - 4.0 * (n - 1.0)) / n;
            for (i, (name, icon, accent)) in profiles.into_iter().enumerate() {
                let r = egui::Rect::from_min_size(egui::pos2(row.left() + i as f32 * (w + 4.0), row.top()), egui::vec2(w, 28.0));
                let resp = inner.interact(r, inner.scope_id().with(("profile", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let selected = pw.profile == name;
                let idle = if resp.hovered() { t.bg_hover_strong() } else { t.bg_hover() };
                let bg = ui::fade(&inner, resp.id.with("sel"), selected, idle, accent, 0.1);
                inner.painter().rect_filled(r, 6.0, bg);
                ui::text_centered(inner.painter(), r.center(), icon, theme::font(theme::ICON_SMALL), if selected { t.text_dark() } else { accent });
                if resp.clicked() && !selected {
                    power::set_profile(name);
                }
            }
            if !pw.degraded.is_empty() {
                inner.add_space(6.0);
                ui::paragraph(&mut inner, &format!("Performance limited: {}", pw.degraded), theme::font(theme::FONT_CAPTION), t.yellow);
            }
            let used = inner.min_rect().height();
            p.ui.add_space(used);
            space(p, 8.0);
            separator(p);
            space(p, 8.0);
        }
        let items: [(&str, egui::Color32, &str, &str, &str); 6] = [
            ("󰌾", t.blue, "Lock", "Lock screen", "lock"),
            ("󰒲", t.mauve, "Suspend", "Sleep, locked", "suspend"),
            ("󰜉", t.green, "Restart", "Restart PC", "restart"),
            ("󰖳", t.blue, "Windows", "Restart into Windows", "windows"),
            ("󰐥", t.red, "Shutdown", "Power off PC", "shutdown"),
            ("󰍃", t.yellow, "Log out", "Exit session", "logout"),
        ];
        for (i, (icon, color, title, sub, action)) in items.into_iter().enumerate() {
            if i > 0 {
                space(p, 8.0);
            }
            if menu_item(p, icon, color, title, sub) {
                if action == "lock" {
                    crate::services::exec_detached(&["sh", "-c", "pidof hyprlock || hyprlock"]);
                    p.close();
                } else {
                    p.view.set_power_action(action);
                }
            }
        }
        return;
    }

    let question = match pw.action.as_str() {
        "suspend" => "Suspend PC?",
        "restart" => "Restart PC?",
        "windows" => "Restart into Windows?",
        "shutdown" => "Power off PC?",
        _ => "Log out?",
    };
    let g = ui::wrapped(p.ui, question, theme::bold(theme::FONT_MEDIUM), t.text_primary(), p.ui.available_width());
    let (rect, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
    p.ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.top()), g, t.text_primary());
    if !pw.error.is_empty() {
        space(p, 12.0);
        let g = ui::wrapped(p.ui, &pw.error, theme::font(theme::FONT_SMALL), t.red, p.ui.available_width());
        let (rect, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
        p.ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.top()), g, t.red);
    }
    space(p, 12.0);
    let (row, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), 32.0), egui::Sense::hover());
    let half = (row.width() - 8.0) / 2.0;
    let no = egui::Rect::from_min_size(row.min, egui::vec2(half, 32.0));
    let yes = egui::Rect::from_min_size(egui::pos2(row.left() + half + 8.0, row.top()), egui::vec2(half, 32.0));
    let id = p.ui.scope_id().with("power-confirm");
    if wide_button(p, no, id.with("no"), "No", t.text_primary(), t.bg_hover(), t.bg_hover_strong(), !pw.pending) {
        p.view.set_power_action("");
    }
    if wide_button(p, yes, id.with("yes"), "Yes", t.text_dark(), t.red, t.button_confirm(), !pw.pending) {
        if pw.action == "logout" {
            p.close();
        }
        power::run(&pw.action);
    }
}

const THUMB_W: f32 = 128.0;
const THUMB_H: f32 = 72.0;
const THUMB_GAP: f32 = 8.0;
const THUMB_COLUMNS: usize = 3;

pub fn wallpaper_width() -> f32 {
    THUMB_COLUMNS as f32 * THUMB_W + (THUMB_COLUMNS - 1) as f32 * THUMB_GAP + 2.0 * theme::POPUP_PADDING
}

/// Click popup: the wallpapers as thumbnails; a click applies one.
pub fn wallpaper_popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::services::wallpapers::Cmd;
    use crate::services::wallpapers::send;
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    let w = p.s.wallpapers.clone();
    let id = egui::Id::unique("wallpapers");

    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), egui::Sense::hover());
    let title = ui::galley(p.ui, "Wallpapers", theme::bold(theme::FONT_NORMAL), t.text_primary());
    p.ui.painter().galley(pos2(row.left(), row.center().y - title.size().y / 2.0), title, t.text_primary());
    let folder = egui::Rect::from_min_size(pos2(row.right() - 24.0, row.top()), vec2(24.0, 24.0));
    let f = p.ui.interact(folder, id.with("import"), if w.importing { egui::Sense::hover() } else { egui::Sense::click() });
    let hot = !w.importing && f.hovered();
    if hot {
        p.ui.painter().rect_filled(folder, 4.0, t.bg_hover());
        f.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    ui::text_centered(p.ui.painter(), folder.center(), "󰉋", theme::font(theme::ICON_SMALL), if hot { t.active_accent() } else { t.text_muted() });
    if !w.importing && f.clicked() {
        send(Cmd::Import);
    }
    if w.importing || !w.applying.is_empty() {
        let g = ui::galley(p.ui, if w.importing { "Importing…" } else { "Applying…" }, theme::font(theme::FONT_SMALL), t.text_muted());
        p.ui.painter().galley(pos2(folder.left() - 8.0 - g.size().x, row.center().y - g.size().y / 2.0), g, t.text_muted());
    }
    space(p, 10.0);
    separator(p);
    if !w.error.is_empty() {
        space(p, 10.0);
        ui::paragraph(p.ui, &w.error, theme::font(theme::FONT_SMALL), t.red);
    }
    space(p, 10.0);
    if w.list.is_empty() {
        space(p, 8.0);
        for line in ["No wallpapers yet.", "Import an image with 󰉋"] {
            let g = ui::galley(p.ui, line, theme::font(theme::FONT_NORMAL), t.text_disabled());
            let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
            p.ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, t.text_disabled());
        }
        space(p, 8.0);
        return;
    }
    let rows = w.list.len().div_ceil(THUMB_COLUMNS);
    let max_h = 3.5 * (THUMB_H + THUMB_GAP);
    egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(p.ui, |ui| {
        let grid_h = rows as f32 * (THUMB_H + THUMB_GAP) - THUMB_GAP;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), grid_h), egui::Sense::hover());
        let veil = theme::alpha(t.crust, 0.6);
        for (i, wp) in w.list.iter().enumerate() {
            let (r, c) = (i / THUMB_COLUMNS, i % THUMB_COLUMNS);
            let cell = egui::Rect::from_min_size(pos2(area.left() + c as f32 * (THUMB_W + THUMB_GAP), area.top() + r as f32 * (THUMB_H + THUMB_GAP)), vec2(THUMB_W, THUMB_H));
            if !ui.is_rect_visible(cell) {
                continue;
            }
            let resp = ui.interact(cell, id.with(("cell", i)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let current = wp.path == w.current;
            let busy = wp.path == w.applying || wp.path == w.queued;
            let painter = ui.painter();
            painter.rect_filled(cell, 6.0, t.bg_widget());
            match &wp.thumb {
                Some(img) => {
                    let tex = ui::texture(ui.ctx(), &format!("wp:{}", wp.path), &wp.path, img);
                    let k = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || current, 0.15);
                    let tint = egui::Color32::from_white_alpha((255.0 * (0.8 + 0.2 * k)) as u8);
                    ui::image_cover_tinted(painter, cell, &tex, 6.0, tint);
                }
                None => ui::text_centered(painter, cell.center(), "󰋩", theme::font(theme::ICON_LARGE), t.text_disabled()),
            }
            if busy {
                painter.rect_filled(cell, 6.0, veil);
                let angle = (ui::time(ui) / 0.8).fract() as f32 * std::f32::consts::TAU;
                let g = ui::galley(ui, "◌", theme::font(theme::ICON_LARGE), t.text_primary());
                let size = g.size();
                let center = cell.center();
                // Rotated around its center.
                let rot = egui::emath::Rot2::from_angle(angle);
                let pos = center - rot * (size / 2.0);
                painter.add(egui::epaint::TextShape::new(pos, g, t.text_primary()).with_angle(angle));
                ui::animate(ui);
            }
            let border = if current { t.active_accent() } else if resp.hovered() { t.text_muted() } else { egui::Color32::TRANSPARENT };
            let border = ui::fade(ui, resp.id.with("border"), current || resp.hovered(), egui::Color32::TRANSPARENT, border, 0.15);
            painter.rect_stroke(cell, 6.0, egui::Stroke::new(2.0, border), egui::StrokeKind::Inside);
            if resp.clicked() {
                send(Cmd::Apply(wp.path.clone()));
            }
        }
    });
}

/// Click popup: screenshots (with a delay), GIFs, color picker and OCR.
pub fn screenshot_popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::services::gif;
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    // The popup closes first: it must not be in the picture.
    const CLOSE_DELAY: f32 = 0.4;
    let id = egui::Id::unique("screenshot-popup");
    let delay: u32 = p.ui.ctx().data(|d| d.get_temp(id.with("delay"))).unwrap_or(0);
    let screen = p.view.monitor.clone();
    let wait = format!("{}", CLOSE_DELAY + delay as f32);
    let capture = |p: &mut super::popup::Popup, mode: &[&str]| {
        let mut args = vec!["sh", "-c", "sleep \"$1\"; shift; hyprshot \"$@\" --raw | swappy -f -", "sh", &wait];
        args.extend_from_slice(mode);
        crate::services::exec_detached(&args);
        p.close();
    };

    let mut header = p.ui.new_child(egui::UiBuilder::new().max_rect(p.ui.available_rect_before_wrap().shrink2(vec2(2.0, 0.0))));
    let g = ui::galley(&header, "Screenshot", theme::bold(theme::FONT_NORMAL), t.text_primary());
    let (r, _) = header.allocate_exact_size(g.size(), egui::Sense::hover());
    header.painter().galley(r.min, g, t.text_primary());
    p.ui.add_space(r.height());
    space(p, 8.0);
    if menu_item(p, "󰩭", t.blue, "Region", "Select an area") {
        capture(p, &["-m", "region"]);
    }
    space(p, 2.0);
    if menu_item(p, "󰖯", t.mauve, "Window", "Click a window") {
        capture(p, &["-m", "window"]);
    }
    space(p, 2.0);
    let sub = if screen.is_empty() { "Click a screen".to_owned() } else { format!("This screen ({screen})") };
    if menu_item(p, "󰍹", t.green, "Monitor", &sub) {
        if screen.is_empty() {
            capture(p, &["-m", "output"]);
        } else {
            capture(p, &["-m", "output", "-m", &screen]);
        }
    }
    space(p, 8.0);

    // Delay: Now, 3s, 5s, 10s.
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), egui::Sense::hover());
    let row = row.shrink2(vec2(2.0, 0.0));
    let icon = ui::galley(p.ui, "󰔟", theme::font(theme::ICON_SMALL), t.text_muted());
    let iw = ui::width(&icon);
    p.ui.painter().galley(pos2(row.left(), row.center().y - icon.size().y / 2.0), icon, t.text_muted());
    let options = [0u32, 3, 5, 10];
    let x0 = row.left() + iw + 4.0 + 4.0;
    let w = (row.right() - x0 - 4.0 * 3.0) / 4.0;
    for (i, option) in options.into_iter().enumerate() {
        let r = egui::Rect::from_min_size(pos2(x0 + i as f32 * (w + 4.0), row.top()), vec2(w, 24.0));
        let resp = p.ui.interact(r, id.with(("delay", option)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = delay == option;
        let idle = if resp.hovered() { t.bg_hover_strong() } else { t.bg_hover() };
        let bg = ui::fade(p.ui, resp.id.with("sel"), selected, idle, t.accent_fill, 0.1);
        p.ui.painter().rect_filled(r, 6.0, bg);
        let label = if option == 0 { "Now".to_owned() } else { format!("{option}s") };
        ui::text_centered(p.ui.painter(), r.center(), &label, theme::bold(theme::FONT_SMALL), if selected { t.text_dark() } else { t.text_primary() });
        if resp.clicked() {
            p.ui.ctx().data_mut(|d| d.insert_temp(id.with("delay"), option));
        }
    }
    space(p, 8.0);
    separator(p);
    space(p, 8.0);

    let g = p.s.gif.clone();
    let start_delay = CLOSE_DELAY + delay as f32;
    if !g.busy() {
        if menu_item(p, "󰵸", t.red, "GIF of a region", "Select an area, then record") {
            gif::start(start_delay, None);
            p.close();
        }
        if !screen.is_empty() {
            space(p, 2.0);
            if menu_item(p, "󰍹", t.red, "GIF of this screen", &format!("Record {screen}")) {
                gif::start(start_delay, Some(screen.clone()));
                p.close();
            }
        }
    } else {
        let converting = g.phase == Phase::Converting;
        let recording = g.phase == Phase::Recording;
        let title = if converting { "Converting GIF..." } else if recording { "Stop recording" } else { "Starting GIF..." };
        let sub = if recording {
            format!("Recording {}", g.format_elapsed())
        } else if g.phase == Phase::Starting {
            "Click to cancel".into()
        } else {
            "Saved to ~/Pictures/gifs".into()
        };
        if menu_item(p, if converting { "󰔟" } else { "󰓛" }, if converting { t.text_muted() } else { t.red }, title, &sub) {
            gif::stop();
            p.close();
        }
    }
    space(p, 8.0);
    separator(p);
    space(p, 8.0);
    if menu_item(p, "󰈊", t.yellow, "Color picker", "Copy a color as hex") {
        crate::services::exec_detached(&[
            "sh",
            "-c",
            "sleep \"$1\"; color=$(hyprpicker -a) && [ -n \"$color\" ] && notify-send --app-name=Color --icon=color-picker \"Color copied\" \"$color\"",
            "sh",
            &format!("{CLOSE_DELAY}"),
        ]);
        p.close();
    }
    space(p, 8.0);
    if menu_item(p, "󰊄", t.pink, "Copy text (OCR)", "Select an area") {
        crate::services::exec_detached(&["bash", &crate::services::script("ocr.sh"), &wait]);
        p.close();
    }
}
