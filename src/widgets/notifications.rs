//! Notification bell (crossed out with do-not-disturb) and the unread count.

use super::Bar;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::PillStyle;
use crate::ui::Part;
use egui::Rect;
use egui::Sense;
use egui::pos2;
use egui::vec2;

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let n = &b.s.notif;
    let id = b.id("notifications");
    let bell = ui::galley(b.ui, if n.dnd { "󰂛" } else { "󰂚" }, theme::font(theme::ICON_MEDIUM), egui::Color32::PLACEHOLDER);
    let badge = (n.unread > 0).then(|| {
        let text = if n.unread > 99 { "99+".to_owned() } else { n.unread.to_string() };
        ui::galley(b.ui, text, theme::bold(theme::FONT_CAPTION), t.text_dark())
    });
    let badge_w = badge.as_ref().map(|g| (g.size().x + 8.0).max(14.0)).unwrap_or(0.0);
    let inner = bell.size().x + if badge.is_some() { 6.0 + badge_w } else { 0.0 };
    let rect = c.take(inner + 16.0);
    let resp = ui::pill(b.ui, id, rect, PillStyle::normal(&t), Sense::click());
    let lit = b.is_open(PopupKind::Notifications) || resp.hovered();
    let color = if n.dnd { t.red } else { ui::fade(b.ui, id.with("bell"), lit, t.text_muted(), t.mauve, 0.15) };
    let x = rect.left() + 8.0;
    let bell_size = bell.size();
    ui::centered(b.ui.painter(), pos2(x + bell_size.x / 2.0, rect.center().y), bell, color);
    if let Some(g) = badge {
        let r = Rect::from_min_size(pos2(x + bell_size.x + 6.0, rect.center().y - 7.0), vec2(badge_w, 14.0));
        b.ui.painter().rect_filled(r, 7.0, if n.dnd { t.red } else { t.accent_fill });
        b.ui.painter().galley(r.center() - g.size() / 2.0, g, t.text_dark());
    }
    b.anchor(PopupKind::Notifications, rect);
    if resp.clicked() {
        b.toggle(PopupKind::Notifications);
    }
}

fn relative_time(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let s = now.saturating_sub(ms) / 1000;
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{} min", s / 60),
        3600..86400 => format!("{} h", s / 3600),
        _ => chrono::DateTime::from_timestamp_millis(ms as i64)
            .map(|d| d.with_timezone(&chrono::Local).format("%-d %b").to_string())
            .unwrap_or_default(),
    }
}

/// Text wrapped to `width`, at most `rows` lines, the last cut with "…".
fn clamped(ui: &egui::Ui, text: &str, font: egui::FontId, color: egui::Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// A history card (NotificationCard.qml, not as a toast).
fn card(p: &mut super::popup::Popup, e: &crate::services::notifications::Entry) {
    use crate::services::notifications::command;
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    let urgency = match e.urgency.as_str() {
        "critical" => t.red,
        "low" => t.blue,
        _ => t.active_accent(),
    };
    let width = p.ui.available_width();
    let text_x = 8.0 + 28.0 + 10.0;
    let text_w = width - text_x - 8.0;
    // The header: app, time, ×.
    let time = ui::galley(p.ui, relative_time(e.time), theme::font(theme::FONT_CAPTION), t.text_disabled());
    let app = ui::elided(p.ui, &e.app_name, theme::bold(theme::FONT_SMALL), t.pink, text_w - 6.0 - time.size().x - 6.0 - 18.0);
    let header_h = app.size().y.max(18.0);
    let summary = (!e.summary.is_empty()).then(|| clamped(p.ui, &e.summary, theme::bold(theme::FONT_SMALL), t.text_primary(), text_w, 2));
    let body = (!e.body.is_empty()).then(|| clamped(p.ui, &e.body, theme::font(theme::FONT_SMALL), t.text_muted(), text_w, 3));
    let buttons: Vec<_> = e.actions.iter().filter(|a| a.identifier != "default" && !a.text.is_empty()).collect();
    // Action buttons flow in rows.
    let mut button_rects = Vec::new();
    let (mut bx, mut by) = (0.0f32, 0.0f32);
    for a in &buttons {
        let g = ui::galley(p.ui, &a.text, theme::bold(theme::FONT_SMALL), t.text_primary());
        let w = ui::width(&g) + 16.0;
        if bx > 0.0 && bx + w > text_w {
            bx = 0.0;
            by += 22.0 + 6.0;
        }
        button_rects.push((egui::Rect::from_min_size(pos2(bx, by), vec2(w, 22.0)), g, a.identifier.clone()));
        bx += w + 6.0;
    }
    let mut col_h = header_h;
    col_h += summary.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
    col_h += body.as_ref().map_or(0.0, |g| 3.0 + g.size().y);
    if !buttons.is_empty() {
        col_h += 3.0 + 4.0 + by + 22.0;
    }
    let content_h = col_h.max(28.0);
    let (rect, resp) = p.ui.allocate_exact_size(vec2(width, content_h + 16.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = p.ui.painter().clone();
    painter.rect_filled(rect, 6.0, t.bg_widget());
    // Icon, centered on the card's height.
    let icon_rect = egui::Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 14.0), vec2(28.0, 28.0));
    let source = if !e.image.is_empty() { &e.image } else { &e.app_icon };
    let tex = p.view.icons.get(p.ui.ctx(), source);
    match tex {
        Some(tex) => ui::image_cover(&painter, icon_rect, &tex, 0.0),
        None => ui::text_centered(&painter, icon_rect.center(), if e.urgency == "critical" { "󰀦" } else { "󰂚" }, theme::font(theme::ICON_LARGE), urgency),
    }
    let x = rect.left() + text_x;
    let mut y = rect.top() + 8.0 + (content_h - col_h) / 2.0;
    let hy = y + header_h / 2.0;
    painter.galley(pos2(x, hy - app.size().y / 2.0), app, t.pink);
    let close = egui::Rect::from_min_size(pos2(x + text_w - 18.0, hy - 9.0), vec2(18.0, 18.0));
    painter.galley(pos2(close.left() - 6.0 - time.size().x, hy - time.size().y / 2.0), time, t.text_disabled());
    let close_resp = p.ui.interact(close, resp.id.with("close"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if close_resp.hovered() {
        painter.rect_filled(close, 4.0, t.bg_hover());
    }
    ui::text_centered(&painter, close.center(), "󰅖", theme::font(theme::FONT_SMALL), if close_resp.hovered() { t.red } else { t.text_disabled() });
    y += header_h;
    if let Some(g) = summary {
        y += 3.0;
        let h = g.size().y;
        painter.galley(pos2(x, y), g, t.text_primary());
        y += h;
    }
    if let Some(g) = body {
        y += 3.0;
        let h = g.size().y;
        painter.galley(pos2(x, y), g, t.text_muted());
        y += h;
    }
    let mut on_button = close_resp.hovered();
    y += 7.0;
    for (r, g, identifier) in button_rects {
        let r = r.translate(vec2(x, y));
        let b = p.ui.interact(r, resp.id.with(("action", &identifier)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        on_button |= b.hovered();
        painter.rect_filled(r, 4.0, if b.hovered() { t.accent_fill } else { t.bg_hover() });
        ui::centered(&painter, r.center(), g, if b.hovered() { t.text_dark() } else { t.text_primary() });
        if b.clicked() && e.has_action(&identifier) {
            command(&["invoke", &e.key.to_string(), &identifier]);
        }
    }
    if close_resp.clicked() || resp.secondary_clicked() {
        command(&["remove", &e.key.to_string()]);
    } else if resp.middle_clicked() {
        if let Some(a) = e.actions.iter().find(|a| a.identifier != "default")
            && e.has_action(&a.identifier)
        {
            command(&["invoke", &e.key.to_string(), &a.identifier]);
        }
    } else if resp.clicked() && !on_button && e.has_action("default") {
        command(&["invoke", &e.key.to_string(), "default"]);
    }
}

/// Click popup: do-not-disturb, clear, and the history.
pub fn popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::services::notifications::command;
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    let n = p.s.notif.clone();

    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), egui::Sense::hover());
    let title = ui::galley(p.ui, "Notifications", theme::bold(theme::FONT_NORMAL), t.text_primary());
    p.ui.painter().galley(pos2(row.left(), row.center().y - title.size().y / 2.0), title, t.text_primary());
    let clear = egui::Rect::from_min_size(pos2(row.right() - 90.0, row.top()), vec2(90.0, 24.0));
    let dnd = egui::Rect::from_min_size(pos2(clear.left() - 8.0 - 82.0, row.top()), vec2(82.0, 24.0));
    let id = egui::Id::unique("notif-popup");
    let d = p.ui.interact(dnd, id.with("dnd"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    p.ui.painter().rect_filled(dnd, 4.0, if n.dnd { t.red } else if d.hovered() { t.bg_hover() } else { t.separator() });
    let parts = vec![
        Part::text(p.ui, if n.dnd { "󰂛" } else { "󰂚" }, theme::font(theme::FONT_SMALL), if n.dnd { t.text_primary() } else { t.mauve }),
        Part::Gap(4.0),
        Part::text(p.ui, if n.dnd { "DND" } else { "DND off" }, theme::bold(theme::FONT_SMALL), if n.dnd { t.text_primary() } else { t.text_muted() }),
    ];
    let w = ui::row_width(&parts);
    ui::paint_row(p.ui.painter(), dnd.center().x - w / 2.0, dnd.center().y, parts);
    if d.clicked() {
        command(&["dnd", "toggle"]);
    }
    let c = p.ui.interact(clear, id.with("clear"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    p.ui.painter().rect_filled(clear, 4.0, if c.hovered() { t.bg_hover() } else { t.separator() });
    ui::text_centered(p.ui.painter(), clear.center(), "Clear history", theme::bold(theme::FONT_SMALL), if c.hovered() { t.red } else { t.text_muted() });
    if c.clicked() {
        command(&["clear"]);
    }
    if n.dnd {
        space(p, 10.0);
        ui::paragraph(p.ui, "Do not disturb: only critical notifications (alarms) pop up.", theme::font(theme::FONT_CAPTION), t.text_muted());
    }
    space(p, 10.0);
    separator(p);
    space(p, 10.0);
    if n.history.is_empty() {
        let g = ui::galley(p.ui, "No recent notifications", theme::font(theme::FONT_NORMAL), t.text_disabled());
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
        p.ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, t.text_disabled());
        return;
    }
    egui::ScrollArea::vertical().max_height(460.0).auto_shrink([false, true]).show(p.ui, |ui| {
        ui.style_mut().spacing.item_spacing = vec2(0.0, 0.0);
        let mut inner = super::popup::Popup { ui, s: p.s, t: p.t, view: p.view };
        for (i, e) in n.history.iter().enumerate() {
            if i > 0 {
                space(&mut inner, 8.0);
            }
            card(&mut inner, e);
        }
    });
}
