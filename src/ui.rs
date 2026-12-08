//! Drawing helpers shared by the widgets: pills, rows of glyphs and text,
//! icon buttons, bars and switches, in the Quickshell bar's look.

use crate::theme;
use crate::theme::Theme;
use egui::Color32;
use egui::CursorIcon;
use egui::FontId;
use egui::Galley;
use egui::Painter;
use egui::Pos2;
use egui::Rect;
use egui::Response;
use egui::Sense;
use egui::Stroke;
use egui::StrokeKind;
use egui::Ui;
use egui::pos2;
use egui::vec2;
use std::sync::Arc;
use std::time::Duration;

/// Continuous animations (equalizer, marquee, blinking) draw at this rate,
/// not at the monitor's: a bar does not need 240 frames a second.
pub const ANIM_FPS: f32 = 30.0;

/// Asks for the next frame of a continuous animation.
pub fn animate(ui: &Ui) {
    ui.ctx().request_repaint_after(Duration::from_secs_f32(1.0 / ANIM_FPS));
}

/// Seconds since the program started (for animations).
pub fn time(ui: &Ui) -> f64 {
    ui.input(|i| i.time)
}

/// `from` to `to` by `t` (0-1).
/// `from` → `to` at `t` (0-1). Mixed premultiplied, as egui keeps colors:
/// from transparent it only fades in, it does not pass through black.
pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(from.r(), to.r()), m(from.g(), to.g()), m(from.b(), to.b()), m(from.a(), to.a()))
}

/// A color that fades to `on` while `cond` holds (Behavior on color).
pub fn fade(ui: &Ui, id: egui::Id, cond: bool, off: Color32, on: Color32, seconds: f32) -> Color32 {
    let t = ui.ctx().animate_bool_with_time(id, cond, seconds);
    mix(off, on, t)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn ease_in_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 }
}

/// Text laid out on one line.
pub fn galley(ui: &Ui, text: impl Into<String>, font: FontId, color: Color32) -> Arc<Galley> {
    ui.painter().layout_no_wrap(text.into(), font, color)
}

/// Width of a line of text as Qt measures it: the advance, or more if the
/// last glyph's ink reaches further (Nerd Font icons are wider than their
/// advance; Qt's naturalTextWidth counts that overhang, egui does not).
pub fn width(g: &Galley) -> f32 {
    let mut right = g.size().x;
    for row in &g.rows {
        for glyph in &row.row.glyphs {
            if !glyph.uv_rect.is_nothing() {
                right = right.max(row.pos.x + glyph.pos.x + glyph.uv_rect.offset.x + glyph.uv_rect.size.x);
            }
        }
    }
    right.ceil()
}

/// Draws `g` centered on `center` (by its Qt width), in `color` where it
/// was laid out with Color32::PLACEHOLDER.
pub fn centered(painter: &Painter, center: Pos2, g: Arc<Galley>, color: Color32) {
    // An icon is centered by its ink: each Nerd Font glyph sits differently
    // in its box (a bell low, a power sign high). Text keeps its line box,
    // so words of a row share a baseline.
    if is_icon(&g.job.text)
        && let Some(ink) = ink_rect(&g)
    {
        // Whole pixels, so it stays crisp.
        painter.galley((center - ink.center().to_vec2()).round(), g, color);
        return;
    }
    let size = vec2(width(&g), g.size().y);
    painter.galley(center - size / 2.0, g, color);
}

/// One glyph from the Private Use Areas (where Nerd Font keeps its icons).
pub fn is_icon(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => matches!(c as u32, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD),
        _ => false,
    }
}

/// The box of what a galley actually paints, relative to its origin.
pub fn ink_rect(g: &Galley) -> Option<Rect> {
    let mut ink: Option<Rect> = None;
    for row in &g.rows {
        for glyph in &row.row.glyphs {
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            let min = row.pos + glyph.pos.to_vec2() + glyph.uv_rect.offset;
            let r = Rect::from_min_size(min, glyph.uv_rect.size);
            ink = Some(ink.map_or(r, |i| i.union(r)));
        }
    }
    ink
}

/// A glyph or text centered on `center`.
pub fn text_centered(painter: &Painter, center: Pos2, text: impl Into<String>, font: FontId, color: Color32) {
    let g = painter.layout_no_wrap(text.into(), font, color);
    centered(painter, center, g, color);
}

/// One piece of a row in a pill.
/// Draws a `Part::Custom` in its box.
pub type DrawFn = Box<dyn FnOnce(&Painter, Rect)>;

pub enum Part {
    Text(Arc<Galley>),
    /// Empty room.
    Gap(f32),
    /// Something drawn by hand in a box of this size.
    Custom(egui::Vec2, DrawFn),
}

impl Part {
    pub fn text(ui: &Ui, text: impl Into<String>, font: FontId, color: Color32) -> Part {
        Part::Text(galley(ui, text, font, color))
    }

    fn width(&self) -> f32 {
        match self {
            Part::Text(g) => width(g),
            Part::Gap(w) => *w,
            Part::Custom(size, _) => size.x,
        }
    }
}

pub fn row_width(parts: &[Part]) -> f32 {
    parts.iter().map(Part::width).sum()
}

/// Draws `parts` side by side, centered vertically on `center_y`, from `x`.
pub fn paint_row(painter: &Painter, x: f32, center_y: f32, parts: Vec<Part>) {
    let mut x = x;
    for part in parts {
        let w = part.width();
        match part {
            Part::Text(g) => {
                // Text: its line box centered. An icon: its ink, so each
                // glyph looks level whatever its place in the box.
                let y = match ink_rect(&g).filter(|_| is_icon(&g.job.text)) {
                    Some(ink) => (center_y - ink.center().y).round(),
                    None => center_y - g.size().y / 2.0,
                };
                painter.galley(pos2(x, y), g, Color32::WHITE);
            }
            Part::Gap(_) => {}
            Part::Custom(size, draw) => draw(painter, Rect::from_min_size(pos2(x, center_y - size.y / 2.0), size)),
        }
        x += w;
    }
}

/// How a pill looks.
#[derive(Clone, Copy)]
pub struct PillStyle {
    pub bg: Color32,
    pub hover_bg: Color32,
    pub border: Color32,
    pub radius: f32,
}

impl PillStyle {
    pub fn normal(t: &Theme) -> Self {
        PillStyle { bg: t.bg_widget(), hover_bg: t.bg_widget(), border: t.pill_border(), radius: theme::PILL_RADIUS }
    }

    pub fn hover(t: &Theme, hover_bg: Color32) -> Self {
        PillStyle { hover_bg, ..Self::normal(t) }
    }
}

/// Where the next pill goes in a row of pills.
#[derive(Clone, Copy)]
pub struct Cursor {
    pub x: f32,
    /// Pills grow to the left (the right side of the bar).
    pub rtl: bool,
    pub center_y: f32,
    pub spacing: f32,
}

impl Cursor {
    /// A rect `width` wide for the next pill, and moves past it.
    pub fn take(&mut self, width: f32) -> Rect {
        let h = theme::PILL_HEIGHT;
        let x0 = if self.rtl { self.x - width } else { self.x };
        let rect = Rect::from_min_size(pos2(x0.round(), (self.center_y - h / 2.0).round()), vec2(width.round(), h));
        if self.rtl {
            self.x = rect.left() - self.spacing;
        } else {
            self.x = rect.right() + self.spacing;
        }
        rect
    }
}

/// A pill (rounded rectangle with the outline) at `rect`, hover-aware;
/// returns its response (clicks, hover).
pub fn pill(ui: &mut Ui, id: egui::Id, rect: Rect, style: PillStyle, sense: Sense) -> Response {
    let resp = ui.interact(rect, id, sense);
    let resp = if sense.senses_click() { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let bg = fade(ui, id.with("bg"), resp.hovered(), style.bg, style.hover_bg, 0.1);
    pill_shape(ui.painter(), rect, bg, style.border, style.radius);
    resp
}

pub fn pill_shape(painter: &Painter, rect: Rect, bg: Color32, border: Color32, radius: f32) {
    painter.rect(rect, radius, bg, Stroke::new(1.0, border), StrokeKind::Inside);
}

/// A pill with a row inside, padded by `pad` on each side.
pub fn row_pill(cursor: &mut Cursor, ui: &mut Ui, id: egui::Id, style: PillStyle, pad: f32, parts: Vec<Part>, sense: Sense) -> Response {
    let width = row_width(&parts) + 2.0 * pad;
    let rect = cursor.take(width);
    let resp = pill(ui, id, rect, style, sense);
    paint_row(ui.painter(), rect.left() + pad, rect.center().y, parts);
    resp
}

/// The 28 px square pills with one glyph (notes, clipboard, power...):
/// IconButton with the pill outline.
pub fn icon_pill(
    cursor: &mut Cursor,
    ui: &mut Ui,
    t: &Theme,
    id: egui::Id,
    icon: &str,
    color: Color32,
    hover_color: Color32,
) -> Response {
    let rect = cursor.take(28.0);
    let resp = pill(ui, id, rect, PillStyle::normal(t), Sense::click());
    let c = fade(ui, id.with("icon"), resp.hovered(), color, hover_color, 0.15);
    text_centered(ui.painter(), rect.center(), icon, theme::font(theme::FONT_NORMAL), c);
    resp
}

/// A glyph button without a pill (inside popups): IconButton.
pub fn icon_button(
    ui: &mut Ui,
    size: egui::Vec2,
    icon: &str,
    points: f32,
    color: Color32,
    hover_color: Color32,
    bg: Color32,
    hover_bg: Color32,
    radius: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { hover_bg } else { bg };
    ui.painter().rect_filled(rect, radius, fill);
    let c = if resp.hovered() { hover_color } else { color };
    text_centered(ui.painter(), rect.center(), icon, theme::font(points), c);
    resp
}

/// A thin horizontal bar filled to `value` (0-1): ProgressBar.
pub fn progress(painter: &Painter, rect: Rect, value: f32, track: Color32, fill: Color32) {
    painter.rect_filled(rect, rect.height() / 2.0, track);
    let w = rect.width() * value.clamp(0.0, 1.0);
    if w > 0.0 {
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(w.max(rect.height()), rect.height())), rect.height() / 2.0, fill);
    }
}

/// Text cut with "…" to fit `max_width` (Text.ElideRight).
pub fn elided(ui: &Ui, text: &str, font: FontId, color: Color32, max_width: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// The point at the middle of `rect`'s left edge plus `dx`.
pub fn left_mid(rect: Rect, dx: f32) -> Pos2 {
    pos2(rect.left() + dx, rect.center().y)
}

/// A texture for `image` in this surface's egui context, made once per
/// `key` (each surface has its own context, so its own copy).
pub fn texture(ctx: &egui::Context, key: &str, url: &str, image: &Arc<egui::ColorImage>) -> egui::TextureHandle {
    let id = egui::Id::unique(("texture", key));
    if let Some((u, tex)) = ctx.data(|d| d.get_temp::<(String, egui::TextureHandle)>(id))
        && u == url
    {
        return tex;
    }
    let tex = ctx.load_texture(key, (**image).clone(), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, (url.to_owned(), tex.clone())));
    tex
}

/// An image filling `rect` (cropped to keep its aspect), with round corners.
pub fn image_cover(painter: &Painter, rect: Rect, tex: &egui::TextureHandle, radius: f32) {
    image_cover_tinted(painter, rect, tex, radius, Color32::WHITE);
}

/// `image_cover` multiplied by `tint` (white with alpha: see-through).
pub fn image_cover_tinted(painter: &Painter, rect: Rect, tex: &egui::TextureHandle, radius: f32, tint: Color32) {
    let [w, h] = tex.resolution();
    let (w, h) = (w as f32, h as f32);
    let (rw, rh) = (rect.width(), rect.height());
    // PreserveAspectCrop: the middle part that has the rect's aspect.
    let scale = (rw / w).max(rh / h);
    let (cw, ch) = (rw / scale / w, rh / scale / h);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(cw, ch));
    let shape = egui::epaint::RectShape::filled(rect, radius, tint).with_texture(tex.id(), uv);
    painter.add(shape);
}

/// A line of parts across the popup, as tall as its tallest part.
pub fn line(ui: &mut Ui, parts: Vec<Part>) -> Response {
    let height = parts
        .iter()
        .map(|p| match p {
            Part::Text(g) => g.size().y,
            Part::Gap(_) => 0.0,
            Part::Custom(size, _) => size.y,
        })
        .fold(0.0, f32::max);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    paint_row(ui.painter(), rect.left(), rect.center().y, parts);
    resp
}

/// "Label:  value" (InfoRow.qml): the value starts at `label_width`.
pub fn info_row(ui: &mut Ui, t: &Theme, label: &str, value: &str, value_color: Color32, label_width: f32) {
    let label = galley(ui, label, theme::font(theme::FONT_NORMAL), t.text_muted());
    let room = ui.available_width() - label_width;
    let value = elided(ui, value, theme::bold(theme::FONT_NORMAL), value_color, room);
    let h = label.size().y.max(value.size().y);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().galley(pos2(rect.left(), rect.center().y - label.size().y / 2.0), label, t.text_muted());
    ui.painter().galley(pos2(rect.left() + label_width, rect.center().y - value.size().y / 2.0), value, value_color);
}

/// A line with `left` from the left edge and `right` against the right one.
pub fn spread(ui: &mut Ui, left: Vec<Part>, right: Vec<Part>) -> Response {
    let tall = |parts: &[Part]| {
        parts
            .iter()
            .map(|p| match p {
                Part::Text(g) => g.size().y,
                Part::Gap(_) => 0.0,
                Part::Custom(size, _) => size.y,
            })
            .fold(0.0, f32::max)
    };
    let height = tall(&left).max(tall(&right));
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let rw = row_width(&right);
    paint_row(ui.painter(), rect.left(), rect.center().y, left);
    paint_row(ui.painter(), rect.right() - rw, rect.center().y, right);
    resp
}

/// A ProgressBar across the popup (6 px).
pub fn progress_line(ui: &mut Ui, t: &Theme, value: f32, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    progress(ui.painter(), rect, value, t.separator(), fill);
}

/// Text cut in the middle with "…" to fit (Text.ElideMiddle).
pub fn elide_middle(ui: &Ui, text: &str, font: FontId, max_width: f32) -> String {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x <= max_width;
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let elided = |keep: usize| -> String {
        let head = keep.div_ceil(2);
        let tail = keep / 2;
        chars[..head].iter().chain(['…'].iter()).chain(chars[chars.len() - tail..].iter()).collect()
    };
    // The most characters that fit, by halves: a long title costs a few
    // layouts, not one per character (each a new galley in egui's cache).
    let (mut lo, mut hi) = (1, chars.len() - 1);
    if hi >= lo && fits(&elided(lo)) {
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(&elided(mid)) { lo = mid } else { hi = mid - 1 }
        }
        return elided(lo);
    }
    "…".into()
}

/// Text wrapped to `width` (Text.Wrap).
pub fn wrapped(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    ui.painter().layout(text.to_owned(), font, color, width)
}

/// A wrapped paragraph across the popup.
pub fn paragraph(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    let g = wrapped(ui, text, font, color, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(rect.min, g, color);
}

/// On/off switch (ToggleSwitch.qml), 34×18. Returns true when clicked; the
/// owner changes the real state, so it never shows one that failed.
pub fn toggle_switch(ui: &mut Ui, t: &Theme, checked: bool, busy: bool, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 18.0), if busy { Sense::hover() } else { Sense::click() });
    let resp = if busy { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) };
    let id = resp.id;
    let k = ui.ctx().animate_bool_with_time(id.with("on"), checked, 0.12);
    let off_bg = if resp.hovered() { t.bg_hover_strong() } else { t.bg_hover() };
    let bg = mix(off_bg, accent, k);
    let alpha_k = if busy { 0.6 } else { 1.0 };
    let painter = ui.painter();
    let border = if checked { Color32::TRANSPARENT } else { t.surface1 };
    painter.rect(rect, 9.0, theme::alpha(bg, alpha_k), Stroke::new(1.0, theme::alpha(border, alpha_k)), StrokeKind::Inside);
    let knob = 12.0;
    let x = rect.left() + 3.0 + (rect.width() - knob - 6.0) * k;
    let knob_color = mix(t.text_muted(), t.text_dark(), k);
    painter.circle_filled(pos2(x + knob / 2.0, rect.center().y), knob / 2.0, theme::alpha(knob_color, alpha_k));
    resp.clicked()
}

/// A small filled button with a label (Scan, Clear...): returns its response.
pub fn text_button(ui: &mut Ui, label: &str, font: FontId, fg: Color32, bg: Color32, hover_bg: Color32, height: f32, pad: f32, radius: f32) -> Response {
    let g = galley(ui, label, font, fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(width(&g) + 2.0 * pad, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(rect, radius, if resp.hovered() { hover_bg } else { bg });
    centered(ui.painter(), rect.center(), g, fg);
    resp
}

/// A volume bar (VolumeSlider.qml) across `rect`: click or drag sets it.
/// Shows the dragged value at once; returns the new value while dragging.
pub fn slider(ui: &mut Ui, id: egui::Id, track: Rect, grab_height: f32, value: f32, track_color: Color32, fill: Color32) -> Option<f32> {
    let grab = Rect::from_center_size(track.center(), vec2(track.width(), grab_height));
    let resp = ui.interact(grab, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let dragging: Option<f32> = ui.ctx().data(|d| d.get_temp(id.with("drag")));
    let mut out = None;
    if (resp.is_pointer_button_down_on() || resp.dragged())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let v = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        if dragging != Some(v) {
            out = Some(v);
        }
        ui.ctx().data_mut(|d| d.insert_temp(id.with("drag"), v));
    } else if dragging.is_some() {
        ui.ctx().data_mut(|d| d.remove::<f32>(id.with("drag")));
    }
    let shown = ui.ctx().data(|d| d.get_temp::<f32>(id.with("drag"))).unwrap_or(value);
    progress(ui.painter(), track, shown, track_color, fill);
    out
}

/// Wheel steps this frame (+ up), for a hovered widget: notches of a
/// wheel; a touchpad's points count 50 to a step.
pub fn wheel(ui: &Ui) -> f32 {
    ui.input(|i| {
        i.raw
            .events
            .iter()
            .filter_map(|e| match e {
                egui::Event::MouseWheel { delta, unit, .. } => Some(match unit {
                    egui::MouseWheelUnit::Point => delta.y / 50.0,
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Page => delta.y * 3.0,
                }),
                _ => None,
            })
            .sum()
    })
}

/// A header line: `left` parts, and a switch on the right end. Returns
/// true when the switch was clicked.
pub fn switch_line(ui: &mut Ui, t: &Theme, left: Vec<Part>, checked: bool, busy: bool, accent: Color32) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0f32.max(row_height(&left))), Sense::hover());
    paint_row(ui.painter(), rect.left(), rect.center().y, left);
    let r = Rect::from_min_size(pos2(rect.right() - 34.0, rect.center().y - 9.0), vec2(34.0, 18.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    toggle_switch(&mut child, t, checked, busy, accent)
}

pub fn row_height(parts: &[Part]) -> f32 {
    parts
        .iter()
        .map(|p| match p {
            Part::Text(g) => g.size().y,
            Part::Gap(_) => 0.0,
            Part::Custom(size, _) => size.y,
        })
        .fold(0.0, f32::max)
}

/// A one-line text field in a frame (the popups' search boxes): `icon` on
/// the left, the hint while empty. Takes the keyboard focus when `focus`.
pub fn text_field(ui: &mut Ui, t: &Theme, rect: Rect, text: &mut String, hint: &str, icon: Option<&str>, focus: bool) -> Response {
    let id = ui.make_persistent_id(("text-field", rect.min.x as i32, rect.min.y as i32));
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    ui.painter().rect(rect, 6.0, t.bg_widget(), Stroke::new(1.0, if focused { t.active_accent() } else { t.separator() }), StrokeKind::Inside);
    let mut left = rect.left() + 8.0;
    if let Some(icon) = icon {
        let g = galley(ui, icon, theme::font(theme::ICON_SMALL), t.text_muted());
        let w = width(&g);
        ui.painter().galley(pos2(left, rect.center().y - g.size().y / 2.0), g, t.text_muted());
        left += w + 6.0;
    }
    let inner = Rect::from_min_max(pos2(left, rect.top()), pos2(rect.right() - 8.0, rect.bottom()));
    let mut style = (**ui.style()).clone();
    style.visuals.selection.bg_fill = t.accent_fill;
    style.visuals.selection.stroke = Stroke::new(1.0, t.text_dark());
    style.visuals.text_cursor.stroke = Stroke::new(1.5, t.text_primary());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.set_style(style);
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .font(theme::font(theme::FONT_NORMAL))
        .text_color(t.text_primary())
        .hint_text(egui::RichText::new(hint).color(t.text_disabled()))
        .desired_width(inner.width())
        .align(egui::Align2::LEFT_CENTER);
    let resp = child.put(inner, edit);
    if focus {
        resp.request_focus();
    }
    resp
}

/// Takes a key press (with `mods`) from this frame's input, so a text
/// field does not also see it.
pub fn take_key(ui: &Ui, mods: egui::Modifiers, key: egui::Key) -> bool {
    ui.input_mut(|i| i.consume_key(mods, key))
}
