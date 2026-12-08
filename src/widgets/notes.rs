//! The notes popup: search the sticky notes, open one, make a new one.

use super::popup::Popup;
use super::popup::space;
use crate::services::notes;
use crate::theme;
use crate::ui;
use egui::Key;
use egui::Modifiers;
use egui::pos2;
use egui::vec2;

const ROW_H: f32 = 40.0;
const MAX_LIST_H: f32 = 360.0;

/// A small labeled button in a header (New, Open all...).
fn header_button(p: &mut Popup, right: f32, top: f32, id: egui::Id, icon: &str, label: &str) -> (egui::Rect, bool) {
    let t = p.t;
    let parts_w = {
        let i = ui::galley(p.ui, icon, theme::font(theme::FONT_SMALL), t.text_muted());
        let l = ui::galley(p.ui, label, theme::bold(theme::FONT_SMALL), t.text_muted());
        ui::width(&i) + 4.0 + ui::width(&l)
    };
    let r = egui::Rect::from_min_size(pos2(right - parts_w - 16.0, top), vec2(parts_w + 16.0, 24.0));
    let resp = p.ui.interact(r, id, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = resp.hovered();
    p.ui.painter().rect_filled(r, 4.0, if hot { t.bg_hover() } else { t.separator() });
    let color = if hot { t.active_accent() } else { t.text_muted() };
    let parts = vec![
        ui::Part::text(p.ui, icon, theme::font(theme::FONT_SMALL), color),
        ui::Part::Gap(4.0),
        ui::Part::text(p.ui, label, theme::bold(theme::FONT_SMALL), color),
    ];
    ui::paint_row(p.ui.painter(), r.left() + 8.0, r.center().y, parts);
    (r, resp.clicked())
}

pub fn popup(p: &mut Popup) {
    let t = p.t;
    let id = egui::Id::unique("notes-popup");
    let ctx = p.ui.ctx().clone();
    let n = p.s.notes.clone();
    let mut query: String = ctx.data(|d| d.get_temp(id.with("query"))).unwrap_or_default();
    let mut selected: usize = ctx.data(|d| d.get_temp(id.with("selected"))).unwrap_or(0);
    let needle = query.trim().to_lowercase();
    let filtered: Vec<&notes::Note> = n.entries.iter().filter(|e| needle.is_empty() || e.title.to_lowercase().contains(&needle)).collect();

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
        notes::open(e);
        p.close();
    }
    if ui::take_key(p.ui, Modifiers::COMMAND, Key::N) {
        notes::run(&["new"]);
        p.close();
    }

    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), egui::Sense::hover());
    let title = ui::galley(p.ui, "Notes", theme::bold(theme::FONT_NORMAL), t.text_primary());
    let tw = title.size().x;
    p.ui.painter().galley(pos2(row.left(), row.center().y - title.size().y / 2.0), title, t.text_primary());
    if !n.entries.is_empty() {
        let count = if needle.is_empty() { n.entries.len().to_string() } else { format!("{} of {}", filtered.len(), n.entries.len()) };
        let g = ui::galley(p.ui, count, theme::font(theme::FONT_SMALL), t.text_muted());
        p.ui.painter().galley(pos2(row.left() + tw + 6.0, row.center().y - g.size().y / 2.0), g, t.text_muted());
    }
    let (open_all, clicked) = header_button(p, row.right(), row.top(), id.with("all"), "󰏌", "Open all");
    if clicked {
        notes::run(&[]);
        p.close();
    }
    if header_button(p, open_all.left() - 6.0, row.top(), id.with("new"), "󰐕", "New").1 {
        notes::run(&["new"]);
        p.close();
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

    if n.loaded && (!n.error.is_empty() || filtered.is_empty()) {
        space(p, 6.0);
        let (text, color) = if !n.error.is_empty() {
            (n.error.as_str(), t.red)
        } else if n.entries.is_empty() {
            ("No notes yet", t.text_disabled())
        } else {
            ("No matches", t.text_disabled())
        };
        let g = ui::wrapped(p.ui, text, theme::font(theme::FONT_NORMAL), color, p.ui.available_width());
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
        p.ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, color);
        space(p, 6.0);
    }
    selected = selected.min(filtered.len().saturating_sub(1));
    if !filtered.is_empty() {
        let height = (filtered.len() as f32 * (ROW_H + 2.0)).min(MAX_LIST_H);
        let mut open = None;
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
                let icon = ui::galley(ui, "󱇗", theme::font(theme::ICON_SMALL), if current { t.active_accent() } else { t.text_muted() });
                let iw = ui::width(&icon);
                ui.painter().galley(pos2(r.left() + 8.0, y - icon.size().y / 2.0), icon, t.text_muted());
                let x = r.left() + 8.0 + iw + 8.0;
                let font = if current { theme::bold(theme::FONT_SMALL) } else { theme::font(theme::FONT_SMALL) };
                let title = ui::elided(ui, &e.title, font, t.text_primary(), r.right() - 8.0 - x);
                let when = ui::galley(ui, notes::ago(e.modified), theme::font(theme::FONT_CAPTION), t.text_muted());
                let h = title.size().y + 1.0 + when.size().y;
                let th = title.size().y;
                ui.painter().galley(pos2(x, y - h / 2.0), title, t.text_primary());
                ui.painter().galley(pos2(x, y - h / 2.0 + th + 1.0), when, t.text_muted());
                if resp.clicked() {
                    open = Some(e.clone());
                }
            }
        });
        if let Some(e) = open {
            notes::open(&e);
            p.close();
        }
        space(p, 8.0);
    }
    let g = ui::galley(p.ui, "↵ open · ↑↓ select · Ctrl+N new · Esc close", theme::font(theme::FONT_CAPTION), t.text_disabled());
    let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), egui::Sense::hover());
    p.ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top()), g, t.text_disabled());
    ctx.data_mut(|d| d.insert_temp(id.with("selected"), selected));
}
