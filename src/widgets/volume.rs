//! Volume pill: output icon (click mutes), a slider (click or drag sets the
//! volume), the level, the microphone (click mutes it) and a chevron that
//! turns while the popup is open. A click elsewhere on the pill opens it.

use super::Bar;
use crate::services::audio;
use crate::services::audio::Which;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::PillStyle;
use egui::CursorIcon;
use egui::Rect;
use egui::Sense;
use egui::epaint::TextShape;
use egui::pos2;
use egui::vec2;

const SLIDER: f32 = 60.0;
const SPACING: f32 = 8.0;

pub fn sink_glyph(volume: f32, muted: bool) -> &'static str {
    if muted || volume <= 0.01 {
        "󰝟"
    } else if volume <= 0.30 {
        "󰕿"
    } else if volume <= 0.70 {
        "󰖀"
    } else {
        "󰕾"
    }
}

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let id = b.id("volume");
    let sink = b.s.audio.sink.clone();
    let source = b.s.audio.source.clone();
    let muted = sink.as_ref().is_none_or(|s| s.muted);
    // While dragging, the slider shows where the pointer is.
    let dragging: Option<f32> = b.ui.ctx().data(|d| d.get_temp(id.with("drag")));
    let volume = dragging.or(sink.as_ref().map(|s| s.volume)).unwrap_or(0.0);

    let icon = ui::galley(b.ui, sink.as_ref().map_or("󰝟", |s| sink_glyph(volume, s.muted)), theme::font(theme::FONT_MEDIUM), if muted { t.red } else { t.blue });
    let label = match &sink {
        None => "N/A".to_owned(),
        Some(s) if s.muted => "Muted".to_owned(),
        Some(_) => format!("{}%", (volume * 100.0).round()),
    };
    let label = ui::galley(b.ui, label, theme::bold(theme::FONT_NORMAL), t.text_primary());
    let mic_muted = source.as_ref().is_none_or(|s| s.muted);
    let mic = source.as_ref().map(|_| ui::galley(b.ui, if mic_muted { "󰍭" } else { "󰍬" }, theme::font(theme::FONT_MEDIUM), if mic_muted { t.red } else { t.text_muted() }));
    let chevron = ui::galley(b.ui, "\u{f107}", theme::bold(theme::FONT_NORMAL), t.text_primary());
    let chevron_box = chevron.size().x.max(chevron.size().y * 0.6).ceil() + 2.0;

    let mut inner = icon.size().x + SPACING + SLIDER + SPACING + label.size().x + SPACING + chevron_box;
    if let Some(m) = &mic {
        inner += m.size().x + SPACING;
    }
    let rect = c.take(inner + 16.0);
    let resp = ui::pill(b.ui, id, rect, PillStyle::normal(&t), Sense::click());
    let cy = rect.center().y;
    let painter = b.ui.painter().clone();
    let mut x = rect.left() + 8.0;

    // Output icon: mute.
    let icon_rect = Rect::from_min_size(pos2(x, cy - icon.size().y / 2.0), icon.size());
    painter.galley(icon_rect.min, icon.clone(), t.blue);
    let icon_resp = b.ui.interact(icon_rect, id.with("mute"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if icon_resp.clicked() && sink.is_some() {
        audio::toggle_mute(Which::Sink);
    }
    x += icon.size().x + SPACING;

    // Slider, with a 28 px tall area to grab.
    let track = Rect::from_min_size(pos2(x, cy - 3.0), vec2(SLIDER, 6.0));
    let fill = if muted { t.text_disabled() } else { t.blue };
    ui::progress(&painter, track, volume, t.separator(), fill);
    let grab = Rect::from_center_size(track.center(), vec2(SLIDER, 28.0));
    let slider = b.ui.interact(grab, id.with("slider"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    if sink.is_some() && (slider.is_pointer_button_down_on() || slider.dragged())
        && let Some(p) = slider.interact_pointer_pos()
    {
        let v = ((p.x - track.left()) / SLIDER).clamp(0.0, 1.0);
        b.ui.ctx().data_mut(|d| d.insert_temp(id.with("drag"), v));
        audio::set_volume(Which::Sink, v);
    } else if dragging.is_some() {
        b.ui.ctx().data_mut(|d| d.remove::<f32>(id.with("drag")));
    }
    x += SLIDER + SPACING;

    let label_size = label.size();
    painter.galley(pos2(x, cy - label_size.y / 2.0), label, t.text_primary());
    x += label_size.x + SPACING;

    // Microphone: mute the default input.
    if let Some(m) = mic {
        let r = Rect::from_min_size(pos2(x, cy - m.size().y / 2.0), m.size());
        painter.galley(r.min, m.clone(), t.text_muted());
        let mic_resp = b.ui.interact(r.expand(2.0), id.with("mic"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if mic_resp.clicked() {
            audio::toggle_mute(Which::Source);
        }
        x += m.size().x + SPACING;
    }

    // Chevron: down while closed, turns up (180°) when the popup opens.
    let open = b.is_open(PopupKind::Volume);
    let turn = b.ui.ctx().animate_bool_with_time(id.with("chevron"), open, 0.18);
    let angle = std::f32::consts::PI * ui::ease_out_cubic(turn);
    let center = pos2(x + chevron_box / 2.0, cy);
    let half = chevron.size() / 2.0;
    let (sin, cos) = angle.sin_cos();
    let offset = vec2(half.x * cos - half.y * sin, half.x * sin + half.y * cos);
    painter.add(TextShape::new(center - offset, chevron, t.text_primary()).with_angle(angle));

    b.anchor(PopupKind::Volume, rect);
    // The icon, slider and microphone take their own clicks (on top).
    if resp.clicked() {
        b.toggle(PopupKind::Volume);
    }
}

fn device_name(n: &audio::Node) -> String {
    if !n.description.is_empty() { n.description.clone() } else if !n.name.is_empty() { n.name.clone() } else { "Unknown device".into() }
}

fn device_icon(n: &audio::Node, sink: bool) -> &'static str {
    if !sink {
        return "󰍬";
    }
    let text = format!("{} {}", n.description, n.name).to_lowercase();
    if text.contains("hdmi") || text.contains("displayport") { "󰍹" } else { "󰓃" }
}

/// DeviceDropdown: the current device; a click lists the others to pick.
fn dropdown(p: &mut super::popup::Popup, which: &str, nodes: &[audio::Node], current: Option<&audio::Node>, accent: egui::Color32, empty: &str, sink: bool) {
    use egui::pos2;
    let t = p.t;
    let id = egui::Id::unique(("dropdown", which));
    let expanded: bool = p.ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    let (rect, resp) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 42.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let bg = ui::fade(p.ui, id.with("bg"), resp.hovered(), t.bg_widget(), t.bg_hover(), 0.1);
    p.ui.painter().rect(rect, 8.0, bg, egui::Stroke::new(1.0, if expanded { accent } else { t.separator() }), egui::StrokeKind::Inside);
    let painter = p.ui.painter().clone();
    let y = rect.center().y;
    let icon = current.map_or("󰖁", |n| device_icon(n, sink));
    ui::text_centered(&painter, pos2(rect.left() + 10.0 + 9.0, y), icon, theme::font(theme::ICON_LARGE), if current.is_some() { accent } else { t.text_disabled() });
    let chevron = ui::galley(p.ui, if expanded { "󰅃" } else { "󰅀" }, theme::font(theme::ICON_SMALL), if expanded { accent } else { t.text_muted() });
    let cw = ui::width(&chevron);
    painter.galley(pos2(rect.right() - 10.0 - cw, y - chevron.size().y / 2.0), chevron, t.text_muted());
    let text_x = rect.left() + 10.0 + 18.0 + 10.0;
    let text_w = rect.right() - 10.0 - cw - 10.0 - text_x;
    let name = current.map(device_name).unwrap_or_else(|| empty.to_owned());
    let name = ui::elided(p.ui, &name, theme::bold(theme::FONT_SMALL), if current.is_some() { t.text_primary() } else { t.text_disabled() }, text_w);
    let detail = current.map(|n| n.profile.clone()).filter(|d| !d.is_empty());
    let detail = detail.map(|d| ui::elided(p.ui, &d, theme::font(theme::FONT_CAPTION), t.text_muted(), text_w));
    let h = name.size().y + detail.as_ref().map_or(0.0, |d| 1.0 + d.size().y);
    let name_h = name.size().y;
    painter.galley(pos2(text_x, y - h / 2.0), name, t.text_primary());
    if let Some(d) = detail {
        painter.galley(pos2(text_x, y - h / 2.0 + name_h + 1.0), d, t.text_muted());
    }
    if resp.clicked() {
        // One list open at a time.
        p.ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::unique(("dropdown", "out")), false);
            d.insert_temp(egui::Id::unique(("dropdown", "in")), false);
            d.insert_temp(id, !expanded);
        });
    }
    if !expanded {
        return;
    }
    super::popup::space(p, 4.0);
    // The list, in a frame.
    let frame_top = p.ui.cursor().top();
    let bg_idx = p.ui.painter().add(egui::Shape::Noop);
    super::popup::space(p, 4.0);
    let inner_w = p.ui.available_width() - 8.0;
    for (i, n) in nodes.iter().enumerate() {
        if i > 0 {
            super::popup::space(p, 2.0);
        }
        let active = current.is_some_and(|c| c.name == n.name);
        let detail = n.profile.clone();
        let height = if detail.is_empty() { 30.0 } else { 38.0 };
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), height), Sense::hover());
        let r = egui::Rect::from_min_size(pos2(r.left() + 4.0, r.top()), vec2(inner_w, height));
        let row = p.ui.interact(r, id.with(("row", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let bg = if active { theme::alpha(accent, 0.16) } else { ui::fade(p.ui, row.id.with("bg"), row.hovered(), egui::Color32::TRANSPARENT, t.bg_hover(), 0.1) };
        painter.rect_filled(r, 6.0, bg);
        if active {
            painter.rect_filled(egui::Rect::from_center_size(pos2(r.left() + 4.5, r.center().y), vec2(3.0, height - 14.0)), 2.0, accent);
        }
        let ry = r.center().y;
        ui::text_centered(&painter, pos2(r.left() + 12.0 + 9.0, ry), device_icon(n, sink), theme::font(theme::ICON_LARGE), if active { accent } else { t.text_muted() });
        let tx = r.left() + 12.0 + 18.0 + 10.0;
        let tw = r.right() - 8.0 - tx;
        let font = if active { theme::bold(theme::FONT_SMALL) } else { theme::font(theme::FONT_SMALL) };
        let label = ui::elided(p.ui, &device_name(n), font, if active { accent } else { t.text_primary() }, tw);
        let det = (!detail.is_empty()).then(|| ui::elided(p.ui, &detail, theme::font(theme::FONT_CAPTION), t.text_muted(), tw));
        let h = label.size().y + det.as_ref().map_or(0.0, |d| 1.0 + d.size().y);
        let lh = label.size().y;
        painter.galley(pos2(tx, ry - h / 2.0), label, t.text_primary());
        if let Some(d) = det {
            painter.galley(pos2(tx, ry - h / 2.0 + lh + 1.0), d, t.text_muted());
        }
        if row.clicked() {
            if !active {
                if sink {
                    audio::set_default_sink(&n.name);
                } else {
                    audio::set_default_source(&n.name);
                }
            }
            p.ui.ctx().data_mut(|d| d.insert_temp(id, false));
        }
    }
    if nodes.is_empty() {
        ui::paragraph(p.ui, empty, theme::font(theme::FONT_SMALL), t.text_disabled());
    }
    super::popup::space(p, 4.0);
    let frame = egui::Rect::from_min_max(pos2(rect.left(), frame_top), pos2(rect.right(), p.ui.cursor().top()));
    p.ui.painter().set(bg_idx, egui::epaint::RectShape::new(frame, 8.0, t.bg_widget(), egui::Stroke::new(1.0, t.separator()), egui::StrokeKind::Inside));
}

/// A row with an icon that mutes, a slider and the level (input volume
/// and application streams).
fn level_row(p: &mut super::popup::Popup, id: egui::Id, which: Which, icon: &str, icon_points: f32, volume: f32, muted: bool, color: egui::Color32, left: f32, right: f32) {
    use egui::pos2;
    let t = p.t;
    let icon_g = ui::galley(p.ui, icon, theme::font(icon_points), if muted { t.red } else { color });
    let label = ui::galley(p.ui, if muted { "Muted".to_owned() } else { format!("{}%", (volume * 100.0).round()) }, theme::font(theme::FONT_SMALL), t.text_muted());
    let h = icon_g.size().y.max(16.0);
    let (rect, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), h), Sense::hover());
    let rect = egui::Rect::from_min_max(pos2(rect.left() + left, rect.top()), pos2(rect.right() - right, rect.bottom()));
    let y = rect.center().y;
    let iw = ui::width(&icon_g);
    let ir = egui::Rect::from_min_size(pos2(rect.left(), y - icon_g.size().y / 2.0), icon_g.size());
    p.ui.painter().galley(ir.min, icon_g, t.text_primary());
    if p.ui.interact(ir.expand(2.0), id.with("mute"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
        audio::toggle_mute(which.clone());
    }
    let lw = 36.0;
    p.ui.painter().galley(pos2(rect.right() - label.size().x, y - label.size().y / 2.0), label, t.text_muted());
    let track = egui::Rect::from_min_max(pos2(rect.left() + iw + 8.0, y - 3.0), pos2(rect.right() - lw - 8.0, y + 3.0));
    if let Some(v) = ui::slider(p.ui, id.with("slider"), track, 16.0, volume, t.separator(), if muted { t.text_disabled() } else { color }) {
        audio::set_volume(which, v);
    }
}

/// Click popup: output and input devices, input level, and each
/// application's streams.
pub fn popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    use crate::ui::Part;
    let t = p.t;
    let a = p.s.audio.clone();

    ui::line(p.ui, vec![Part::text(p.ui, "Output Devices", theme::bold(theme::FONT_NORMAL), t.blue)]);
    space(p, 8.0);
    dropdown(p, "out", &a.sinks, a.sink.as_ref(), t.blue, "No outputs", true);

    if !a.sources.is_empty() {
        space(p, 12.0);
        separator(p);
        space(p, 12.0);
        ui::line(p.ui, vec![Part::text(p.ui, "Input Devices", theme::bold(theme::FONT_NORMAL), t.green)]);
        space(p, 8.0);
        dropdown(p, "in", &a.sources, a.source.as_ref(), t.green, "No inputs", false);
        if let Some(src) = &a.source {
            space(p, 8.0);
            let icon = if src.muted { "󰍭" } else { "󰍬" };
            level_row(p, egui::Id::unique("input-level"), Which::Source, icon, theme::FONT_MEDIUM, src.volume, src.muted, t.green, 8.0, 4.0);
        }
    }

    if !a.streams.is_empty() {
        space(p, 12.0);
        separator(p);
        space(p, 12.0);
        ui::line(p.ui, vec![Part::text(p.ui, "Applications", theme::bold(theme::FONT_NORMAL), t.mauve)]);
        space(p, 2.0);
        // Grouped by program, in the order they appeared.
        let mut groups: Vec<(String, String, Vec<&audio::Stream>)> = Vec::new();
        for s in &a.streams {
            match groups.iter_mut().find(|g| g.0 == s.app_key) {
                Some(g) => g.2.push(s),
                None => groups.push((s.app_key.clone(), s.app.clone(), vec![s])),
            }
        }
        for (_, name, streams) in groups {
            space(p, 8.0);
            let grouped = streams.len() > 1;
            if grouped {
                ui::spread(
                    p.ui,
                    vec![
                        Part::text(p.ui, "󰓃", theme::font(theme::FONT_MEDIUM), t.mauve),
                        Part::Gap(8.0),
                        Part::Text(ui::elided(p.ui, &name, theme::bold(theme::FONT_SMALL), t.text_primary(), p.ui.available_width() - 90.0)),
                    ],
                    vec![Part::text(p.ui, format!("{} streams", streams.len()), theme::font(theme::FONT_CAPTION), t.text_muted())],
                );
            }
            let mut seen: std::collections::HashMap<String, usize> = Default::default();
            for (i, s) in streams.iter().enumerate() {
                let has_title = !s.media.is_empty() && s.media != name;
                let label = if !grouped {
                    if has_title { format!("{name} — {}", s.media) } else { name.clone() }
                } else {
                    let base = if has_title { s.media.clone() } else { format!("Stream {}", i + 1) };
                    let n = seen.entry(base.clone()).or_default();
                    *n += 1;
                    if *n > 1 { format!("{base} ({n})") } else { base }
                };
                space(p, 6.0);
                let indent = if grouped { 16.0 } else { 0.0 };
                let id = egui::Id::unique(("stream", s.index));
                let icon = if s.muted { "󰝟" } else if grouped { "󰕾" } else { "󰓃" };
                let icon_pt = if grouped { theme::FONT_NORMAL } else { theme::FONT_MEDIUM };
                // Label line: icon (mutes), name, level.
                let font = if grouped { theme::font(theme::FONT_SMALL) } else { theme::bold(theme::FONT_SMALL) };
                let icon_g = ui::galley(p.ui, icon, theme::font(icon_pt), if s.muted { t.red } else { t.mauve });
                let level = ui::galley(p.ui, if s.muted { "Muted".to_owned() } else { format!("{}%", (s.volume * 100.0).round()) }, theme::font(theme::FONT_SMALL), t.text_muted());
                let room = p.ui.available_width() - indent - ui::width(&icon_g) - 8.0 - 8.0 - level.size().x;
                let label_g = ui::elided(p.ui, &label, font, if grouped { t.text_muted() } else { t.text_primary() }, room);
                let h = icon_g.size().y.max(label_g.size().y);
                let (rect, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), h), Sense::hover());
                let y = rect.center().y;
                let x0 = rect.left() + indent;
                let ir = egui::Rect::from_min_size(egui::pos2(x0, y - icon_g.size().y / 2.0), icon_g.size());
                let iw = ui::width(&icon_g);
                p.ui.painter().galley(ir.min, icon_g, t.text_primary());
                if p.ui.interact(ir.expand(2.0), id.with("mute"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    audio::toggle_mute(Which::Stream(s.index));
                }
                p.ui.painter().galley(egui::pos2(x0 + iw + 8.0, y - label_g.size().y / 2.0), label_g, t.text_primary());
                p.ui.painter().galley(egui::pos2(rect.right() - level.size().x, y - level.size().y / 2.0), level, t.text_muted());
                // Slider under it, indented by 20 (and 4 from the right).
                space(p, 4.0);
                let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 6.0), Sense::hover());
                let track = egui::Rect::from_min_max(egui::pos2(r.left() + indent + 20.0, r.top()), egui::pos2(r.right() - 4.0, r.bottom()));
                if let Some(v) = ui::slider(p.ui, id.with("slider"), track, 16.0, s.volume, t.separator(), if s.muted { t.text_disabled() } else { t.mauve }) {
                    audio::set_volume(Which::Stream(s.index), v);
                }
            }
        }
    }
}
