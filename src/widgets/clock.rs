//! Clock pill ("Mon 7 Dec  19:47"); click opens the calendar. While an
//! alarm rings it turns yellow and blinks.

use super::Bar;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::PillStyle;
use egui::Sense;

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let id = b.id("clock");
    let ringing = !b.s.reminders.ringing.is_empty();
    let now = chrono::Local::now();
    let text = format!("{}{}", if ringing { "󰀠  " } else { "" }, now.format("%a %-d %b  %H:%M"));
    // Laid out without a color, painted with the hover's.
    let text = ui::galley(b.ui, text, theme::bold(theme::FONT_NORMAL), egui::Color32::PLACEHOLDER);
    let mut style = PillStyle::hover(&t, t.bg_hover());
    if ringing {
        style.border = t.yellow;
    }
    let rect = c.take(text.size().x + 16.0);
    let resp = ui::pill(b.ui, id, rect, style, Sense::click());
    let color = if ringing {
        // Blinks: down to 35 % and back, a second per cycle.
        let phase = (ui::time(b.ui) % 1.0) as f32;
        let k = ui::ease_in_out_quad(if phase < 0.5 { phase * 2.0 } else { 2.0 - phase * 2.0 });
        ui::animate(b.ui);
        crate::theme::alpha(t.yellow, 1.0 - 0.65 * k)
    } else {
        ui::fade(b.ui, id.with("text"), resp.hovered(), t.text_primary(), t.mauve, 0.1)
    };
    let pos = rect.center() - text.size() / 2.0;
    b.ui.painter().galley(pos, text, color);
    b.anchor(PopupKind::Calendar, resp.rect);
    if resp.clicked() {
        b.toggle(PopupKind::Calendar);
    }
}
