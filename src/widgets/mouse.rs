//! Battery of the wireless mouse; hidden while there is no reading.

use super::Bar;
use crate::services::mouse::LOW_PERCENT;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::Part;
use crate::ui::PillStyle;
use egui::Sense;

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let m = &b.s.mouse;
    let Some(percent) = m.percent else { return };
    let color = if m.charging {
        t.green
    } else if percent <= LOW_PERCENT {
        t.red
    } else if percent <= 30 {
        t.yellow
    } else {
        t.green
    };
    let mut parts = vec![
        Part::text(b.ui, "󰍽", theme::font(theme::ICON), color),
        Part::Gap(4.0),
        Part::text(b.ui, format!("{percent}%"), theme::bold(theme::FONT_NORMAL), t.text_primary()),
    ];
    if m.charging {
        parts.push(Part::Gap(4.0));
        parts.push(Part::text(b.ui, "󱐋", theme::font(theme::ICON_SMALL), t.yellow));
    }
    ui::row_pill(c, b.ui, b.id("mouse"), PillStyle::normal(&t), 8.0, parts, Sense::hover());
}
