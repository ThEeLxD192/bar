//! The keyboard shortcuts sheet (Super+/): a dimmed full-screen layer with
//! a card of shortcuts in columns. Escape or a click outside closes it.

use crate::services::cheatsheet::Section;
use crate::state::State;
use crate::theme;
use crate::ui;
use egui::Color32;
use egui::Rect;
use egui::Sense;
use egui::Ui;
use egui::pos2;
use egui::vec2;

const COLUMNS: usize = 3;

pub struct CheatsheetView {
    fonts_set: bool,
    pub close: bool,
}

impl CheatsheetView {
    pub fn new() -> Self {
        CheatsheetView { fonts_set: false, close: false }
    }

    pub fn ui(&mut self, ui: &mut Ui, s: &State) {
        if !self.fonts_set {
            ui.ctx().set_fonts(egui_wayland::theme::fonts());
            self.fonts_set = true;
            ui.ctx().request_discard("fonts");
            return;
        }
        let Some(t) = s.theme else { return };
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close = true;
        }
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, theme::alpha(t.crust, 0.6));
        let sheet = &s.cheatsheet;

        // Columns: each section goes to the shortest one so far.
        let mut columns: Vec<Vec<&Section>> = vec![Vec::new(); COLUMNS];
        let mut heights = [0usize; COLUMNS];
        for section in &sheet.sections {
            let i = (0..COLUMNS).min_by_key(|i| heights[*i]).unwrap();
            columns[i].push(section);
            heights[i] += section.rows.len() + 2;
        }
        columns.retain(|c| !c.is_empty());

        // Measure: chip widths per section, text widths per column.
        let small_bold = theme::bold(theme::FONT_SMALL);
        let small = theme::font(theme::FONT_SMALL);
        let chip_w = |text: &str| ui::width(&ui::galley(ui, text, small_bold.clone(), Color32::WHITE)) + 12.0;
        let row_h = 20.0;
        let mut col_sizes = Vec::new();
        for col in &columns {
            let mut w: f32 = 0.0;
            let mut h: f32 = 0.0;
            for (k, section) in col.iter().enumerate() {
                if k > 0 {
                    h += 16.0;
                }
                let title = ui::galley(ui, &section.title, theme::bold(theme::FONT_NORMAL), Color32::WHITE);
                h += title.size().y + 2.0;
                w = w.max(title.size().x);
                let chips = section.rows.iter().map(|r| r.chips.iter().map(|c| chip_w(c)).sum::<f32>() + 4.0 * (r.chips.len().saturating_sub(1)) as f32).fold(0.0, f32::max);
                for r in &section.rows {
                    let text = ui::galley(ui, &r.text, small.clone(), Color32::WHITE);
                    w = w.max(chips + 14.0 + text.size().x);
                    h += 6.0 + row_h;
                }
            }
            col_sizes.push((w, h));
        }
        let content_w = col_sizes.iter().map(|c| c.0).sum::<f32>() + 32.0 * (col_sizes.len().saturating_sub(1)) as f32;
        let header = ui::galley(ui, "Keyboard shortcuts", theme::bold(theme::FONT_LARGE), t.text_primary());
        let footer = ui::galley(ui, "Edit the descriptions in ~/.config/hypr/hyprland.lua (description = \"…\" on each bind).", theme::font(theme::FONT_CAPTION), t.text_disabled());
        let header_h = header.size().y.max(theme::px(theme::ICON_XXL) * 1.2);
        let cols_h = col_sizes.iter().map(|c| c.1).fold(0.0, f32::max);
        let error_h = if sheet.error.is_empty() { 0.0 } else { theme::px(theme::FONT_SMALL) * 1.4 + 14.0 };
        let content_h = header_h + 14.0 + error_h + cols_h + 14.0 + footer.size().y;
        let width = (content_w.max(footer.size().x).max(header.size().x + 200.0) + 48.0).min(screen.width() - 80.0);
        let height = (content_h + 40.0).min(screen.height() - 80.0);
        let card = Rect::from_center_size(screen.center(), vec2(width, height));

        // A click outside the card closes.
        let bg = ui.interact(screen, ui.scope_id().with("cheatsheet-bg"), Sense::click());
        if bg.clicked() && !bg.interact_pointer_pos().is_some_and(|p| card.contains(p)) {
            self.close = true;
        }
        ui.painter().rect(card, theme::POPUP_RADIUS, t.bg_popup(), egui::Stroke::new(1.0, t.border_popup()), egui::StrokeKind::Inside);
        let painter = ui.painter().with_clip_rect(card.shrink(1.0));
        let left = card.left() + 24.0;
        let right = card.right() - 24.0;
        let mut y = card.top() + 20.0;

        let icon = ui::galley(ui, "󰌌", theme::font(theme::ICON_XXL), t.active_accent());
        let cy = y + header_h / 2.0;
        let iw = ui::width(&icon);
        painter.galley(pos2(left, cy - icon.size().y / 2.0), icon, t.active_accent());
        painter.galley(pos2(left + iw + 10.0, cy - header.size().y / 2.0), header, t.text_primary());
        let esc = ui::galley(ui, "Esc to close", small.clone(), t.text_disabled());
        painter.galley(pos2(right - esc.size().x, cy - esc.size().y / 2.0), esc, t.text_disabled());
        y += header_h + 14.0;
        if !sheet.error.is_empty() {
            let g = ui::galley(ui, &sheet.error, small.clone(), t.red);
            painter.galley(pos2(left, y), g, t.red);
            y += error_h;
        }

        let mut x = left;
        for (col, (w, _)) in columns.iter().zip(&col_sizes) {
            let mut cy = y;
            for (k, section) in col.iter().enumerate() {
                if k > 0 {
                    cy += 16.0;
                }
                let title = ui::galley(ui, &section.title, theme::bold(theme::FONT_NORMAL), t.pink);
                let th = title.size().y;
                painter.galley(pos2(x, cy), title, t.pink);
                cy += th + 2.0;
                let chips_w = section.rows.iter().map(|r| r.chips.iter().map(|c| chip_w(c)).sum::<f32>() + 4.0 * (r.chips.len().saturating_sub(1)) as f32).fold(0.0, f32::max);
                for r in &section.rows {
                    cy += 6.0;
                    let mut cx = x;
                    for c in &r.chips {
                        let cw = chip_w(c);
                        let chip = Rect::from_min_size(pos2(cx, cy), vec2(cw, row_h));
                        painter.rect(chip, 4.0, t.bg_hover(), egui::Stroke::new(1.0, t.surface1), egui::StrokeKind::Inside);
                        ui::text_centered(&painter, chip.center(), c, small_bold.clone(), t.text_primary());
                        cx += cw + 4.0;
                    }
                    let text = ui::galley(ui, &r.text, small.clone(), t.text_muted());
                    painter.galley(pos2(x + chips_w + 14.0, cy + row_h / 2.0 - text.size().y / 2.0), text, t.text_muted());
                    cy += row_h;
                }
            }
            x += w + 32.0;
        }
        let fy = (y + cols_h + 14.0).min(card.bottom() - 20.0 - footer.size().y);
        painter.galley(pos2(left, fy), footer, t.text_disabled());
    }
}
