//! The clipboard history popup: search, copy back, delete.

use super::popup::Popup;
use super::popup::space;
use crate::services::clipboard::Cmd;
use crate::services::clipboard::send;
use crate::theme;
use crate::ui;
use egui::Key;
use egui::Modifiers;
use egui::pos2;
use egui::vec2;

const ROW_H: f32 = 30.0;
const MAX_LIST_H: f32 = 380.0;

pub fn popup(p: &mut Popup) {
    let t = p.t;
    let id = egui::Id::unique("clipboard-popup");
    let entries = &p.s.clipboard.entries;
    let ctx = p.ui.ctx().clone();
    let mut query: String = ctx.data(|d| d.get_temp(id.with("query"))).unwrap_or_default();
    let mut selected: usize = ctx.data(|d| d.get_temp(id.with("selected"))).unwrap_or(0);
    let confirm_since: Option<f64> = ctx.data(|d| d.get_temp(id.with("confirm")));
    let now = ui::time(p.ui);
    let confirm = confirm_since.is_some_and(|since| now - since < 3.0);
    if let Some(since) = confirm_since.filter(|_| confirm) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((since + 3.0 - now).max(0.05)));
    }

    let needle = query.trim().to_lowercase();
    let filtered: Vec<&crate::services::clipboard::Entry> =
        entries.iter().filter(|e| needle.is_empty() || e.text.to_lowercase().contains(&needle)).collect();

    // Keys first, so the search field does not take them.
    let mut moved = false;
    if ui::take_key(p.ui, Modifiers::NONE, Key::ArrowDown) && selected + 1 < filtered.len() {
        selected += 1;
        moved = true;
    }
    if ui::take_key(p.ui, Modifiers::NONE, Key::ArrowUp) && selected > 0 {
        selected -= 1;
        moved = true;
    }
    if ui::take_key(p.ui, Modifiers::NONE, Key::Enter)
        && let Some(e) = filtered.get(selected)
    {
        send(Cmd::Copy(e.id.clone()));
        p.close();
    }
    if ui::take_key(p.ui, Modifiers::SHIFT, Key::Delete)
        && let Some(e) = filtered.get(selected)
    {
        send(Cmd::Remove(e.id.clone()));
    }

    // Header: title, count, Clear all.
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), egui::Sense::hover());
    let title = ui::galley(p.ui, "Clipboard", theme::bold(theme::FONT_NORMAL), t.text_primary());
    let tw = title.size().x;
    p.ui.painter().galley(pos2(row.left(), row.center().y - title.size().y / 2.0), title, t.text_primary());
    if !entries.is_empty() {
        let count = if needle.is_empty() { entries.len().to_string() } else { format!("{} of {}", filtered.len(), entries.len()) };
        let g = ui::galley(p.ui, count, theme::font(theme::FONT_SMALL), t.text_muted());
        p.ui.painter().galley(pos2(row.left() + tw + 8.0, row.center().y - g.size().y / 2.0), g, t.text_muted());
        let r = egui::Rect::from_min_size(pos2(row.right() - 90.0, row.top()), vec2(90.0, 24.0));
        let resp = p.ui.interact(r, id.with("wipe"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let bg = if confirm { t.red } else if resp.hovered() { t.bg_hover() } else { t.separator() };
        p.ui.painter().rect_filled(r, 4.0, bg);
        let fg = if confirm { t.text_dark() } else if resp.hovered() { t.red } else { t.text_muted() };
        ui::text_centered(p.ui.painter(), r.center(), if confirm { "Confirm" } else { "Clear all" }, theme::bold(theme::FONT_SMALL), fg);
        if resp.clicked() {
            if confirm {
                ctx.data_mut(|d| d.remove::<f64>(id.with("confirm")));
                send(Cmd::Wipe);
            } else {
                ctx.data_mut(|d| d.insert_temp(id.with("confirm"), now));
                ctx.request_repaint_after(std::time::Duration::from_secs(3));
            }
        }
    }
    space(p, 8.0);

    let (field, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 30.0), egui::Sense::hover());
    let before = query.clone();
    ui::text_field(p.ui, &t, field, &mut query, "Search…", Some("󰍉"), true);
    if query != before {
        selected = 0;
        moved = true;
    }
    ctx.data_mut(|d| d.insert_temp(id.with("query"), query));
    space(p, 8.0);

    if p.s.clipboard.loaded && filtered.is_empty() {
        space(p, 6.0);
        let text = if entries.is_empty() { "Clipboard history is empty" } else { "No matches" };
        let g = ui::galley(p.ui, text, theme::font(theme::FONT_NORMAL), t.text_disabled());
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
        p.ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, t.text_disabled());
        space(p, 6.0);
    }
    selected = selected.min(filtered.len().saturating_sub(1));
    if !filtered.is_empty() {
        let height = (filtered.len() as f32 * (ROW_H + 2.0)).min(MAX_LIST_H);
        egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).auto_shrink([false, true]).show_rows(p.ui, ROW_H, filtered.len(), |ui, range| {
            ui.style_mut().spacing.item_spacing = vec2(0.0, 2.0);
            for i in range {
                let e = filtered[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), egui::Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.hovered() && ui.input(|inp| inp.pointer.delta() != egui::Vec2::ZERO) {
                    selected = i;
                }
                if moved && i == selected {
                    ui.scroll_to_rect(r, None);
                }
                let current = i == selected;
                let bg = if current { t.bg_active() } else if resp.hovered() { t.bg_hover() } else { egui::Color32::TRANSPARENT };
                ui.painter().rect_filled(r, 6.0, bg);
                let y = r.center().y;
                let icon = ui::galley(ui, if e.is_image { "󰋩" } else { "󰈙" }, theme::font(theme::ICON_SMALL), if current { t.active_accent() } else { t.text_muted() });
                let iw = ui::width(&icon);
                ui.painter().galley(pos2(r.left() + 8.0, y - icon.size().y / 2.0), icon, t.text_muted());
                let close = egui::Rect::from_min_size(pos2(r.right() - 4.0 - 22.0, y - 11.0), vec2(22.0, 22.0));
                let x = r.left() + 8.0 + iw + 8.0;
                let mut font = theme::font(theme::FONT_SMALL);
                if e.is_image {
                    font = theme::font(theme::FONT_SMALL);
                }
                let mut job = egui::text::LayoutJob::single_section(
                    e.text.replace('\n', " "),
                    egui::TextFormat { font_id: font, color: if e.is_image { t.text_muted() } else { t.text_primary() }, italics: e.is_image, ..Default::default() },
                );
                job.wrap = egui::text::TextWrapping { max_width: close.left() - 8.0 - x, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
                let g = ui.painter().layout_job(job);
                ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, t.text_primary());
                let x_resp = ui.interact(close, resp.id.with("x"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if current || resp.hovered() || x_resp.hovered() {
                    if x_resp.hovered() {
                        ui.painter().rect_filled(close, 4.0, t.bg_hover());
                    }
                    ui::text_centered(ui.painter(), close.center(), "󰅖", theme::font(theme::FONT_SMALL), if x_resp.hovered() { t.red } else { t.text_disabled() });
                }
                if x_resp.clicked() {
                    send(Cmd::Remove(e.id.clone()));
                } else if resp.clicked() {
                    send(Cmd::Copy(e.id.clone()));
                    p.view.close = true;
                }
            }
        });
        space(p, 8.0);
    }
    let g = ui::galley(p.ui, "↵ copy · ↑↓ select · Shift+Del delete · Esc close", theme::font(theme::FONT_CAPTION), t.text_disabled());
    let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
    p.ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, t.text_disabled());
    ctx.data_mut(|d| d.insert_temp(id.with("selected"), selected));
}
