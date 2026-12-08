//! Bluetooth pill: off, on, or connected (blue). Click opens the popup.

use super::Bar;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::PillStyle;
use egui::Sense;

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let bt = &b.s.bt;
    let id = b.id("bluetooth");
    let rect = c.take(32.0);
    let resp = ui::pill(b.ui, id, rect, PillStyle::normal(&t), Sense::click());
    let (powered, connected) = (bt.powered(), bt.any_connected());
    let icon = if !powered { "󰂲" } else if connected { "󰂱" } else { "󰂯" };
    let lit = b.is_open(PopupKind::Bluetooth) || resp.hovered();
    let color = if connected { t.blue } else { ui::fade(b.ui, id.with("icon"), lit, t.text_muted(), t.active_accent(), 0.15) };
    ui::text_centered(b.ui.painter(), rect.center(), icon, theme::font(theme::ICON), color);
    b.anchor(PopupKind::Bluetooth, rect);
    if resp.clicked() {
        b.toggle(PopupKind::Bluetooth);
    }
}

fn glyph_for(icon: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| icon.contains(w));
    if has(&["headset", "headphone"]) {
        "󰋋"
    } else if has(&["audio", "speaker"]) {
        "󰓃"
    } else if has(&["gaming", "joystick"]) {
        "󰊗"
    } else if has(&["mouse"]) {
        "󰍽"
    } else if has(&["keyboard"]) {
        "󰌌"
    } else if has(&["phone"]) {
        "󰏲"
    } else if has(&["computer"]) {
        "󰟀"
    } else if has(&["video-display", "tv"]) {
        "󰔂"
    } else {
        "󰂯"
    }
}

/// One device: icon, name, state; click connects, disconnects or pairs;
/// × forgets a known one.
fn device_row(p: &mut super::popup::Popup, d: &crate::services::bluetooth::Device) {
    use crate::services::bluetooth::Cmd;
    use crate::services::bluetooth::send;
    use egui::CursorIcon;
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    let (rect, resp) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 38.0), Sense::click());
    let busy = d.busy.is_some();
    let resp = if busy { resp.on_hover_cursor(CursorIcon::Progress) } else { resp.on_hover_cursor(CursorIcon::PointingHand) };
    let bg = if d.connected {
        theme::alpha(t.blue, 0.16)
    } else {
        ui::fade(p.ui, resp.id.with("bg"), resp.hovered(), egui::Color32::TRANSPARENT, t.bg_hover(), 0.1)
    };
    p.ui.painter().rect_filled(rect, 6.0, bg);
    let painter = p.ui.painter().clone();
    let y = rect.center().y;
    ui::text_centered(&painter, pos2(rect.left() + 10.0 + 9.0, y), glyph_for(&d.icon), theme::font(theme::ICON_LARGE), if d.connected { t.blue } else { t.text_muted() });
    let detail = match d.busy {
        Some(b) => b.to_owned(),
        None => {
            let mut parts = vec![if d.connected { "Connected" } else if d.paired { "Paired" } else { "Click to pair" }.to_owned()];
            if let (true, Some(b)) = (d.connected, d.battery) {
                parts.push(format!("{b}%"));
            }
            parts.join(" · ")
        }
    };
    let text_x = rect.left() + 10.0 + 18.0 + 10.0;
    let forget = d.paired && !busy;
    let text_w = rect.right() - 6.0 - if forget { 20.0 + 10.0 } else { 0.0 } - text_x;
    let name_font = if d.connected { theme::bold(theme::FONT_SMALL) } else { theme::font(theme::FONT_SMALL) };
    let name = ui::elided(p.ui, &d.name, name_font, if d.connected { t.blue } else { t.text_primary() }, text_w);
    let detail = ui::elided(p.ui, &detail, theme::font(theme::FONT_CAPTION), t.text_muted(), text_w);
    let h = name.size().y + 1.0 + detail.size().y;
    let name_h = name.size().y;
    painter.galley(pos2(text_x, y - h / 2.0), name, t.text_primary());
    painter.galley(pos2(text_x, y - h / 2.0 + name_h + 1.0), detail, t.text_muted());
    let mut on_forget = false;
    if forget {
        let r = egui::Rect::from_center_size(pos2(rect.right() - 6.0 - 10.0, y), vec2(20.0, 20.0));
        let x = p.ui.interact(r, resp.id.with("forget"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if x.hovered() {
            painter.rect_filled(r, 4.0, t.bg_hover());
        }
        ui::text_centered(&painter, r.center(), "󰅖", theme::font(theme::FONT_SMALL), if x.hovered() { t.red } else { t.text_disabled() });
        on_forget = x.hovered();
        if x.clicked() {
            send(Cmd::Forget(d.path.clone()));
        }
    }
    if resp.clicked() && !busy && !on_forget {
        send(if d.connected {
            Cmd::Disconnect(d.path.clone())
        } else if d.paired {
            Cmd::Connect(d.path.clone())
        } else {
            Cmd::Pair(d.path.clone())
        });
    }
}

/// Click popup: power, paired devices, and a scan to add new ones.
pub fn popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::services::bluetooth::Cmd;
    use crate::services::bluetooth::send;
    use crate::ui::Part;
    let t = p.t;
    let bt = p.s.bt.clone();
    let powered = bt.powered();
    let scanning = powered && bt.adapter.as_ref().is_some_and(|a| a.discovering);

    // Header: icon, title, switch.
    let left = vec![
        Part::text(p.ui, if powered { "󰂯" } else { "󰂲" }, theme::font(theme::ICON_LARGE), if powered { t.blue } else { t.text_muted() }),
        Part::Gap(8.0),
        Part::text(p.ui, "Bluetooth", theme::bold(theme::FONT_NORMAL), t.text_primary()),
    ];
    p.ui.horizontal(|ui| {
        ui.set_width(ui.available_width());
        let resp = ui::line(ui, left);
        let _ = resp;
    });
    if let Some(a) = &bt.adapter {
        // The switch sits on the header's right end.
        let header = p.ui.min_rect();
        let r = egui::Rect::from_min_size(egui::pos2(header.right() - 34.0, header.bottom() - (header.height() + 18.0) / 2.0), egui::vec2(34.0, 18.0));
        let mut child = p.ui.new_child(egui::UiBuilder::new().max_rect(r));
        if ui::toggle_switch(&mut child, &t, a.powered, a.busy, t.blue) {
            send(Cmd::Power(!a.powered));
        }
    }
    match &bt.adapter {
        None => {
            space(p, 8.0);
            ui::paragraph(p.ui, "No Bluetooth adapter found.", theme::font(theme::FONT_SMALL), t.text_muted());
        }
        Some(a) if a.blocked => {
            space(p, 8.0);
            ui::paragraph(p.ui, "The adapter is blocked (rfkill unblock bluetooth).", theme::font(theme::FONT_CAPTION), t.yellow);
        }
        _ => {}
    }
    if !powered {
        return;
    }
    space(p, 8.0);
    separator(p);
    space(p, 8.0);
    ui::line(p.ui, vec![Part::text(p.ui, "Devices", theme::bold(theme::FONT_SMALL), t.text_muted())]);
    space(p, 8.0);
    let mut paired: Vec<_> = bt.devices.iter().filter(|d| d.paired).collect();
    paired.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    if paired.is_empty() {
        ui::paragraph(p.ui, "No paired devices. Scan to add one.", theme::font(theme::FONT_SMALL), t.text_disabled());
    }
    for (i, d) in paired.iter().enumerate() {
        if i > 0 {
            space(p, 2.0);
        }
        device_row(p, d);
    }

    // "Add a device" and the scan button.
    space(p, 12.0);
    let label = ui::galley(p.ui, if scanning { "Searching…" } else { "Add a device" }, theme::bold(theme::FONT_SMALL), t.text_muted());
    let (rect, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), 22.0), Sense::hover());
    p.ui.painter().galley(egui::pos2(rect.left(), rect.center().y - label.size().y / 2.0), label, t.text_muted());
    let button_label = if scanning { "Stop" } else { "Scan" };
    let g = ui::galley(p.ui, button_label, theme::bold(theme::FONT_SMALL), t.text_muted());
    let bw = ui::width(&g) + 20.0;
    let br = egui::Rect::from_min_size(egui::pos2(rect.right() - bw, rect.top()), egui::vec2(bw, 22.0));
    let mut child = p.ui.new_child(egui::UiBuilder::new().max_rect(br));
    let (fg, bg, hover) = if scanning { (t.text_dark(), t.blue, t.blue) } else { (t.text_muted(), t.bg_hover(), t.bg_hover_strong()) };
    if ui::text_button(&mut child, button_label, theme::bold(theme::FONT_SMALL), fg, bg, hover, 22.0, 10.0, 4.0).clicked() {
        send(Cmd::Scan(!scanning));
    }

    let mut found: Vec<_> = bt.devices.iter().filter(|d| !d.paired && d.has_name).collect();
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    if scanning && found.is_empty() {
        space(p, 8.0);
        ui::paragraph(p.ui, "Put the device in pairing mode.", theme::font(theme::FONT_SMALL), t.text_disabled());
    }
    if !found.is_empty() {
        space(p, 8.0);
        egui::ScrollArea::vertical().max_height(200.0).auto_shrink([false, true]).show(p.ui, |ui| {
            let mut child = super::popup::Popup { ui, s: p.s, t: p.t, view: p.view };
            for (i, d) in found.iter().enumerate() {
                if i > 0 {
                    space(&mut child, 2.0);
                }
                device_row(&mut child, d);
            }
        });
    }
}
