//! Media pill (Spotify): cover, title and artist scrolling when they do not
//! fit, and a little equalizer while it plays. Click opens the player.

use super::Bar;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use egui::Color32;
use egui::Rect;
use egui::Sense;
use egui::Ui;
use egui::pos2;
use egui::vec2;

const TEXT_MAX: f32 = 142.0;

/// Where a marquee's text is (0 = start), seconds into its cycle: a pause,
/// out to the end, a longer pause, back (MarqueeText.qml).
fn marquee_offset(overflow: f32, t: f64) -> f32 {
    let out = (overflow * 0.035).clamp(1.4, 6.0) as f64;
    let back = (overflow * 0.05).clamp(1.8, 8.0) as f64;
    let cycle = 0.9 + out + 1.8 + back;
    let p = t % cycle;
    if p < 0.9 {
        0.0
    } else if p < 0.9 + out {
        overflow * ((p - 0.9) / out) as f32
    } else if p < 0.9 + out + 1.8 {
        overflow
    } else {
        overflow * (1.0 - ((p - 0.9 - out - 1.8) / back) as f32)
    }
}

/// One line clipped to `rect`, scrolling while `active` if it overflows.
pub fn marquee(ui: &Ui, rect: Rect, galley: std::sync::Arc<egui::Galley>, color: Color32, active: bool, start: f64) {
    let overflow = galley.size().x - rect.width();
    let dx = if active && overflow > 2.0 { marquee_offset(overflow, ui::time(ui) - start) } else { 0.0 };
    if active && overflow > 2.0 {
        ui::animate(ui);
    }
    let painter = ui.painter().with_clip_rect(rect);
    painter.galley(pos2(rect.left() - dx, rect.center().y - galley.size().y / 2.0), galley, color);
}

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let Some(player) = b.s.media.player.clone() else { return };
    let id = b.id("media");
    let playing = player.playing;
    let title = ui::galley(b.ui, if player.title.is_empty() { "Spotify" } else { &player.title }, theme::bold(theme::FONT_SMALL), t.text_primary());
    let artist = ui::galley(b.ui, if player.artist.is_empty() { "Spotify" } else { &player.artist }, theme::font(theme::FONT_CAPTION), t.text_muted());
    let text_w = title.size().x.max(artist.size().x).min(TEXT_MAX);
    // Cover 22, 10, text, 10, equalizer (3 bars of 2 with 2 between).
    let inner = 22.0 + 10.0 + text_w + 10.0 + 10.0;
    let rect = c.take(inner + 30.0);
    let open = b.is_open(PopupKind::Media);
    let resp = b.ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = ui::fade(b.ui, id.with("bg"), open || resp.hovered(), t.media_pill, t.media_pill_hover, 0.1);
    let border = if open { t.media_pill_border_active() } else { t.pill_border() };
    ui::pill_shape(b.ui.painter(), rect, bg, border, theme::PILL_RADIUS);

    let mut x = rect.left() + 15.0;
    let cy = rect.center().y;
    let art = Rect::from_min_size(pos2(x, cy - 11.0), vec2(22.0, 22.0));
    cover(b, art, 6.0, theme::ICON_SMALL);
    x += 32.0;

    // Title and artist, as a column centered on the pill.
    let h = title.size().y + artist.size().y;
    let top = cy - h / 2.0;
    let start = b.ui.ctx().data(|d| d.get_temp::<(String, f64)>(id.with("since"))).filter(|(k, _)| *k == player.title).map(|(_, s)| s);
    let start = start.unwrap_or_else(|| {
        let now = ui::time(b.ui);
        b.ui.ctx().data_mut(|d| d.insert_temp(id.with("since"), (player.title.clone(), now)));
        now
    });
    let title_h = title.size().y;
    marquee(b.ui, Rect::from_min_size(pos2(x, top), vec2(text_w, title_h)), title, t.text_primary(), playing, start);
    marquee(b.ui, Rect::from_min_size(pos2(x, top + title_h), vec2(text_w, artist.size().y)), artist, t.text_muted(), playing, start);
    x += text_w + 10.0;

    // Equalizer: three bars bouncing to 11 px while it plays.
    let color = if playing { theme::SPOTIFY_GREEN } else { theme::alpha(t.text_muted(), 0.65) };
    let now = ui::time(b.ui);
    for (i, rest) in [5.0f32, 10.0, 7.0].into_iter().enumerate() {
        let h = if playing {
            ui::animate(b.ui);
            let up = 0.26 + i as f64 * 0.07;
            let down = 0.30 + i as f64 * 0.06;
            let p = now % (up + down);
            let k = if p < up { ui::ease_in_out_quad((p / up) as f32) } else { 1.0 - ui::ease_in_out_quad(((p - up) / down) as f32) };
            rest + (11.0 - rest) * k
        } else {
            rest
        };
        let r = Rect::from_center_size(pos2(x + 1.0 + i as f32 * 4.0, cy), vec2(2.0, h));
        b.ui.painter().rect_filled(r, 1.0, color);
    }

    b.anchor(PopupKind::Media, rect);
    if resp.clicked() {
        b.toggle(PopupKind::Media);
    }
}

/// The cover art, or the placeholder (Spotify glyph on a dark square).
pub fn cover(b: &mut Bar, rect: Rect, radius: f32, glyph_points: f32) {
    draw_cover(b.ui, b.s, &b.t, rect, radius, glyph_points, b.t.media_art_placeholder);
}

/// The track's cover, or Spotify's glyph while there is none.
fn draw_cover(ui: &Ui, s: &crate::state::State, t: &crate::theme::Theme, rect: Rect, radius: f32, glyph_points: f32, placeholder: Color32) {
    if let Some((url, img)) = &s.media.art {
        let tex = ui::texture(ui.ctx(), "media-art", url, img);
        ui::image_cover(ui.painter(), rect, &tex, radius);
        return;
    }
    ui.painter().rect_filled(rect, radius, placeholder);
    ui::text_centered(ui.painter(), rect.center(), "󰓇", theme::font(glyph_points), t.green);
}

fn format_time(us: i64) -> String {
    let s = (us / 1_000_000).max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

/// Click popup: cover, track, position and the controls.
pub fn popup(p: &mut super::popup::Popup) {
    use crate::services::media::Cmd;
    use crate::services::media::send;
    use egui::CursorIcon;
    use egui::Sense;
    let t = p.t;
    let Some(player) = p.s.media.player.clone() else {
        p.close();
        return;
    };
    let active = player.playing;
    if active {
        // The position line moves every second.
        p.ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000));
    }

    // Cover 60, then three marquee lines, then the close button.
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 60.0), Sense::hover());
    let art = Rect::from_min_size(row.min, vec2(60.0, 60.0));
    draw_cover(p.ui, p.s, &t, art, 8.0, theme::ICON_ART, t.bg_widget());
    let close = Rect::from_center_size(pos2(row.right() - 12.5, row.center().y), vec2(25.0, 25.0));
    let text_x = art.right() + 12.0;
    let text_w = close.left() - 12.0 - text_x;
    let id = p.ui.scope_id().with("media-popup");
    let start = p.ui.ctx().data(|d| d.get_temp::<(String, f64)>(id.with("since"))).filter(|(k, _)| *k == player.title).map(|(_, s)| s);
    let start = start.unwrap_or_else(|| {
        let now = ui::time(p.ui);
        p.ui.ctx().data_mut(|d| d.insert_temp(id.with("since"), (player.title.clone(), now)));
        now
    });
    let or = |a: &str, b: &str| if a.is_empty() { b.to_owned() } else { a.to_owned() };
    let lines = [
        (or(&player.title, "No track playing"), theme::bold(theme::FONT_LARGE), t.text_primary()),
        (or(&player.artist, "Spotify"), theme::font(theme::FONT_NORMAL), t.text_muted()),
        (or(&player.album, "Spotify"), theme::font(theme::FONT_SMALL), t.text_disabled()),
    ];
    let galleys: Vec<_> = lines.iter().map(|(s, f, c)| (ui::galley(p.ui, s, f.clone(), *c), *c)).collect();
    let h: f32 = galleys.iter().map(|(g, _)| g.size().y).sum::<f32>() + 6.0;
    let mut y = row.center().y - h / 2.0;
    for (g, c) in galleys {
        let gh = g.size().y;
        marquee(p.ui, Rect::from_min_size(pos2(text_x, y), vec2(text_w, gh)), g, c, active, start);
        y += gh + 3.0;
    }
    let mut child = p.ui.new_child(egui::UiBuilder::new().max_rect(close));
    if ui::icon_button(&mut child, vec2(25.0, 25.0), "󰅖", theme::FONT_NORMAL, t.text_muted(), t.red, Color32::TRANSPARENT, t.bg_hover(), 12.5).clicked() {
        p.close();
    }

    // Position: elapsed, bar (click seeks), length.
    p.ui.add_space(9.0);
    let position = player.position_now();
    let small = theme::font(theme::FONT_SMALL);
    let elapsed = ui::galley(p.ui, format_time(position), small.clone(), t.text_muted());
    let total = ui::galley(p.ui, format_time(player.length), small, t.text_muted());
    let (line, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), elapsed.size().y), Sense::hover());
    let cy = line.center().y;
    let ew = elapsed.size().x;
    let tw = total.size().x;
    p.ui.painter().galley(pos2(line.left(), cy - elapsed.size().y / 2.0), elapsed, t.text_muted());
    p.ui.painter().galley(pos2(line.right() - tw, cy - total.size().y / 2.0), total, t.text_muted());
    let track = Rect::from_min_max(pos2(line.left() + ew + 7.0, cy - 2.0), pos2(line.right() - tw - 7.0, cy + 2.0));
    let value = if player.length > 0 { position as f32 / player.length as f32 } else { 0.0 };
    if player.can_control && player.length > 0 {
        let resp = p.ui.interact(track.expand2(vec2(0.0, 6.0)), id.with("seek"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked()
            && let Some(at) = resp.interact_pointer_pos()
        {
            let k = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0);
            send(Cmd::Seek((k as f64 * player.length as f64) as i64));
        }
    }
    ui::progress(p.ui.painter(), track, value, t.separator(), t.green);

    // Controls, centered: shuffle 28, previous 34, play 42, next 34, loop 28.
    p.ui.add_space(9.0);
    let loop_status = player.loop_status.clone();
    let mut buttons: Vec<(f32, &str, f32, Color32, bool, u8)> = Vec::new();
    if let Some(on) = player.shuffle {
        buttons.push((28.0, "󰒝", theme::ICON_LARGE, if on { t.green } else { t.text_muted() }, player.can_control, 0));
    }
    let dim = |ok: bool, c: Color32| if ok { c } else { theme::alpha(c, 0.4) };
    buttons.push((34.0, "󰒮", theme::ICON_XL, dim(player.can_previous, t.text_primary()), player.can_previous, 1));
    buttons.push((42.0, if player.playing { "󰏤" } else { "󰐊" }, theme::ICON_XXL, t.text_dark(), player.can_play_pause, 2));
    buttons.push((34.0, "󰒭", theme::ICON_XL, dim(player.can_next, t.text_primary()), player.can_next, 3));
    if let Some(status) = &loop_status {
        let icon = if status == "Track" { "󰑘" } else { "󰑖" };
        buttons.push((28.0, icon, theme::ICON_LARGE, if status != "None" { t.mauve } else { t.text_muted() }, player.can_control, 4));
    }
    let total_w: f32 = buttons.iter().map(|b| b.0).sum::<f32>() + 12.0 * (buttons.len() - 1) as f32;
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 42.0), Sense::hover());
    let mut x = row.center().x - total_w / 2.0;
    for (size, icon, points, color, enabled, action) in buttons {
        let r = Rect::from_min_size(pos2(x, row.center().y - size / 2.0), vec2(size, size));
        x += size + 12.0;
        let resp = p.ui.interact(r, id.with(("button", action)), if enabled { Sense::click() } else { Sense::hover() });
        let hovered = enabled && resp.hovered();
        if enabled {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
        }
        let bg = if action == 2 {
            if hovered { t.active_accent_secondary() } else { t.accent_fill }
        } else if hovered {
            t.bg_hover()
        } else {
            Color32::TRANSPARENT
        };
        p.ui.painter().circle_filled(r.center(), size / 2.0, bg);
        ui::text_centered(p.ui.painter(), r.center(), icon, theme::font(points), color);
        if enabled && resp.clicked() {
            send(match action {
                0 => Cmd::Shuffle(!player.shuffle.unwrap_or(false)),
                1 => Cmd::Previous,
                2 => Cmd::PlayPause,
                3 => Cmd::Next,
                _ => Cmd::Loop(match loop_status.as_deref() {
                    Some("None") => "Playlist",
                    Some("Playlist") => "Track",
                    _ => "None",
                }),
            });
        }
    }
}
