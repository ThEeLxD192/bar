//! Weather pill: a glyph for the conditions and the temperature; hovering
//! shows the details and the forecast, a click fetches again.

use super::Bar;
use crate::services::weather::Tone;
use crate::state::PopupKind;
use crate::theme;
use crate::theme::Theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::Part;
use crate::ui::PillStyle;
use egui::Color32;
use egui::Sense;

pub fn tone_color(t: &Theme, tone: Tone) -> Color32 {
    match tone {
        Tone::Sun => t.yellow,
        Tone::Rain => t.blue,
        Tone::Storm => t.mauve,
        Tone::Snow => t.text_primary(),
        Tone::Muted => t.text_muted(),
    }
}

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let w = &b.s.weather;
    let (icon, tone) = crate::services::weather::glyph(w.code.as_deref());
    let parts = vec![
        Part::text(b.ui, icon, theme::font(theme::ICON_SMALL), tone_color(&t, tone)),
        Part::Gap(6.0),
        Part::text(b.ui, w.temp.clone(), theme::bold(theme::FONT_NORMAL), t.text_primary()),
    ];
    let resp = ui::row_pill(c, b.ui, b.id("weather"), PillStyle::normal(&t), 8.0, parts, Sense::click());
    b.anchor(PopupKind::Weather, resp.rect);
    b.hover(PopupKind::Weather, resp.hovered());
    if resp.clicked() {
        crate::services::weather::refresh();
    }
}

/// Hover popup: place, conditions, details and the three-day forecast.
pub fn popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use egui::pos2;
    use egui::vec2;
    let t = p.t;
    let w = p.s.weather.clone();
    let (icon, tone) = crate::services::weather::glyph(w.code.as_deref());

    // Icon, then the city and the conditions.
    let icon = ui::galley(p.ui, icon, theme::font(theme::ICON_XXL), tone_color(&t, tone));
    let text_x = ui::width(&icon) + 10.0;
    let text_w = p.ui.available_width() - text_x;
    let city = ui::wrapped(p.ui, &w.city, theme::bold(theme::FONT_NORMAL), t.text_primary(), text_w);
    let cond = ui::wrapped(p.ui, &w.condition, theme::font(theme::FONT_SMALL), if w.available { t.text_muted() } else { t.red }, text_w);
    let text_h = city.size().y + 2.0 + cond.size().y;
    let h = text_h.max(icon.size().y);
    let (rect, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), h), Sense::hover());
    let painter = p.ui.painter();
    painter.galley(pos2(rect.left(), rect.center().y - icon.size().y / 2.0), icon, t.text_primary());
    let top = rect.center().y - text_h / 2.0;
    let city_h = city.size().y;
    painter.galley(pos2(rect.left() + text_x, top), city, t.text_primary());
    painter.galley(pos2(rect.left() + text_x, top + city_h + 2.0), cond, t.text_muted());

    space(p, 8.0);
    separator(p);
    space(p, 8.0);
    ui::info_row(p.ui, &t, "Temperature:", &w.temp, t.yellow, 100.0);
    space(p, 4.0);
    ui::info_row(p.ui, &t, "Humidity:", &w.humidity, t.blue, 100.0);
    space(p, 4.0);
    ui::info_row(p.ui, &t, "Wind:", &w.wind, t.green, 100.0);
    space(p, 8.0);
    separator(p);
    space(p, 8.0);

    ui::line(p.ui, vec![Part::text(p.ui, "Forecast", theme::bold(theme::FONT_SMALL), t.text_muted())]);
    space(p, 6.0);
    if w.forecast.is_empty() {
        let failed = w.forecast_failed && !w.forecast_loading;
        let text = if failed { "Forecast unavailable" } else { "Loading forecast…" };
        ui::line(p.ui, vec![Part::text(p.ui, text, theme::font(theme::FONT_SMALL), if failed { t.red } else { t.text_disabled() })]);
    }
    for (i, day) in w.forecast.iter().enumerate() {
        if i > 0 {
            space(p, 4.0);
        }
        let row_h = theme::px(theme::FONT_NORMAL) * 1.35;
        let (rect, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), row_h), Sense::hover());
        let painter = p.ui.painter();
        let y = rect.center().y;
        let at = |x: f32, g: &std::sync::Arc<egui::Galley>| pos2(x, y - g.size().y / 2.0);
        // Columns: label 44, icon 20, condition (fills), rain 38, temps 58; 8 apart.
        let label = ui::galley(p.ui, &day.label, theme::bold(theme::FONT_NORMAL), t.text_primary());
        painter.galley(at(rect.left(), &label), label, t.text_primary());
        let (glyph, tone) = crate::services::weather::glyph(Some(&day.code));
        ui::text_centered(painter, pos2(rect.left() + 44.0 + 8.0 + 10.0, y), glyph, theme::font(theme::ICON_SMALL), tone_color(&t, tone));
        let cond_x = rect.left() + 44.0 + 8.0 + 20.0 + 8.0;
        let temps_w = 58.0;
        let rain_w = 38.0;
        let cond_w = rect.right() - cond_x - 8.0 - rain_w - 8.0 - temps_w;
        let cond = ui::elided(p.ui, &day.condition, theme::font(theme::FONT_SMALL), t.text_muted(), cond_w);
        painter.galley(at(cond_x, &cond), cond, t.text_muted());
        let rain = ui::galley(p.ui, format!("󰖌{}%", day.rain_chance), theme::font(theme::FONT_SMALL), t.blue);
        let rain_right = rect.right() - temps_w - 8.0;
        painter.galley(at(rain_right - ui::width(&rain), &rain), rain, t.blue);
        let max = ui::galley(p.ui, format!("{}°", day.max_c), theme::bold(theme::FONT_SMALL), t.yellow);
        let min = ui::galley(p.ui, format!(" / {}°", day.min_c), theme::bold(theme::FONT_SMALL), t.text_muted());
        let min_x = rect.right() - min.size().x;
        painter.galley(at(min_x - max.size().x, &max), max, t.yellow);
        painter.galley(at(min_x, &min), min, t.text_muted());
    }
}
