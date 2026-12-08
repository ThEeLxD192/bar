//! Workspaces 1-10, and after a separator those pinned to this monitor
//! (98: Discord on DP-3, 99: games on HDMI-A-1; keep in sync with the
//! workspace rules in ~/.config/hypr/hyprland.lua).

use super::Bar;
use crate::theme;
use crate::ui;
use egui::Color32;
use egui::CursorIcon;
use egui::Rect;
use egui::Sense;
use egui::Stroke;
use egui::StrokeKind;
use egui::pos2;
use egui::vec2;

const SPECIAL: [(i32, &str, &str); 2] = [(98, "DP-3", "󰭹"), (99, "HDMI-A-1", "󰊴")];
const BUTTON: f32 = 24.0;
const SPACING: f32 = 6.0;

pub fn pill(b: &mut Bar, center_x: f32, center_y: f32) {
    let t = b.t;
    let monitor = b.view.monitor.clone();
    let special: Vec<_> = SPECIAL.iter().filter(|(_, m, _)| *m == monitor).collect();
    let count = 10 + special.len();
    let mut width = count as f32 * BUTTON + (count - 1) as f32 * SPACING;
    if !special.is_empty() {
        // The separator and its spacing.
        width += 1.0 + SPACING;
    }
    let rect = Rect::from_center_size(pos2(center_x, center_y), vec2(width + 16.0, theme::PILL_HEIGHT)).round();
    b.ui.painter().rect(rect, 10.0, t.bg_widget(), Stroke::new(1.0, t.pill_border()), StrokeKind::Inside);

    let active = b.s.hypr.active.get(&monitor).copied();
    let mut x = rect.left() + 8.0;
    let button = |b: &mut Bar, x: f32, id: i32, icon: Option<&str>| {
        let r = Rect::from_min_size(pos2(x, center_y - BUTTON / 2.0), vec2(BUTTON, BUTTON));
        let resp = b.ui.interact(r, b.id("ws").with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let is_active = active == Some(id);
        let occupied = b.s.hypr.occupied.contains(&id);
        let (accent, occupied_color) = if icon.is_some() { (t.accent_fill_secondary, t.pink) } else { (t.accent_fill, t.text_primary()) };
        let fill = if is_active {
            accent
        } else if occupied {
            t.bg_hover()
        } else {
            Color32::TRANSPARENT
        };
        let text = if is_active {
            t.text_dark()
        } else if occupied {
            occupied_color
        } else {
            t.text_disabled()
        };
        let fid = b.id("ws-color").with(id);
        let ctx = b.ui.ctx().clone();
        let fill = animated_color(&ctx, fid.with("fill"), fill, 0.15);
        let text = animated_color(&ctx, fid.with("text"), text, 0.15);
        b.ui.painter().circle_filled(r.center(), BUTTON / 2.0, fill);
        let (label, font) = match icon {
            Some(i) => (i.to_owned(), theme::bold(theme::ICON_SMALL)),
            None => (id.to_string(), theme::bold(theme::FONT_NORMAL)),
        };
        ui::text_centered(b.ui.painter(), r.center(), label, font, text);
        if resp.clicked() {
            crate::services::hyprland::focus_workspace(id);
        }
    };
    for id in 1..=10 {
        button(b, x, id, None);
        x += BUTTON + SPACING;
    }
    if !special.is_empty() {
        b.ui.painter().rect_filled(Rect::from_center_size(pos2(x, center_y), vec2(1.0, 14.0)), 0.0, t.pill_border());
        x += 1.0 + SPACING;
        for (id, _, icon) in special {
            button(b, x, *id, Some(icon));
            x += BUTTON + SPACING;
        }
    }
}

/// A color that glides to `target` over `seconds` whenever it changes
/// (Behavior on color { ColorAnimation }).
pub fn animated_color(ctx: &egui::Context, id: egui::Id, target: Color32, seconds: f32) -> Color32 {
    let now = ctx.input(|i| i.time);
    let (from, to, since) = ctx.data(|d| d.get_temp::<(Color32, Color32, f64)>(id)).unwrap_or((target, target, -1.0));
    let (from, to, since) = if to != target {
        // Start from where it is now.
        let t = if since < 0.0 { 1.0 } else { ((now - since) as f32 / seconds).clamp(0.0, 1.0) };
        let current = ui::mix(from, to, t);
        ctx.data_mut(|d| d.insert_temp(id, (current, target, now)));
        (current, target, now)
    } else {
        (from, to, since)
    };
    let t = if since < 0.0 { 1.0 } else { ((now - since) as f32 / seconds).clamp(0.0, 1.0) };
    if t < 1.0 {
        ctx.request_repaint();
    }
    ui::mix(from, to, t)
}
