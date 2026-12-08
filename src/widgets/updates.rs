//! Updates pill: only there while an app has a newer release (or one is
//! being installed); a click opens the list, with installed and new
//! versions and the button that installs them all.

use super::Bar;
use crate::services::updates;
use crate::services::updates::Phase;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::Part;
use crate::ui::PillStyle;
use egui::Sense;

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let u = &b.s.updates;
    let busy = matches!(u.phase, Phase::Installing(_) | Phase::Restarting | Phase::Failed(_));
    if u.pending.is_empty() && !busy {
        return;
    }
    let t = b.t;
    let open = b.is_open(PopupKind::Updates);
    let color = if matches!(u.phase, Phase::Failed(_)) { t.red } else { t.active_accent() };
    let icon = if busy { "󰇚" } else { "󰚰" };
    let mut parts = vec![Part::text(b.ui, icon, theme::font(theme::FONT_NORMAL), color)];
    if !u.pending.is_empty() {
        parts.push(Part::Gap(5.0));
        parts.push(Part::text(b.ui, u.pending.len().to_string(), theme::bold(theme::FONT_SMALL), if open { color } else { t.text_primary() }));
    }
    let resp = ui::row_pill(c, b.ui, b.id("updates"), PillStyle::normal(&t), 9.0, parts, Sense::click());
    b.anchor(PopupKind::Updates, resp.rect);
    if resp.clicked() {
        b.toggle(PopupKind::Updates);
    }
}

/// Click popup: each app with its installed and new version, then
/// "Update all" (or what is happening).
pub fn popup(p: &mut super::popup::Popup) {
    use super::popup::separator;
    use super::popup::space;
    let t = p.t;
    let u = p.s.updates.clone();

    let checked = match (&u.phase, &u.checked) {
        (Phase::Checking, _) => "Checking…".to_owned(),
        (_, Some(at)) => format!("Checked {at}"),
        (_, None) => String::new(),
    };
    ui::spread(
        p.ui,
        vec![Part::text(p.ui, "Updates", theme::bold(theme::FONT_SMALL), t.text_muted())],
        vec![Part::text(p.ui, checked, theme::font(theme::FONT_CAPTION), t.text_disabled())],
    );
    space(p, 8.0);
    separator(p);
    space(p, 8.0);

    if u.pending.is_empty() {
        let text = if u.error.is_some() { "Could not reach GitHub" } else { "Everything is up to date" };
        let color = if u.error.is_some() { t.red } else { t.text_muted() };
        ui::line(p.ui, vec![Part::text(p.ui, text, theme::font(theme::FONT_NORMAL), color)]);
    }
    for (i, pending) in u.pending.iter().enumerate() {
        if i > 0 {
            space(p, 6.0);
        }
        let from = pending.installed.clone().unwrap_or_else(|| "local".to_owned());
        ui::spread(
            p.ui,
            vec![Part::text(p.ui, pending.name, theme::bold(theme::FONT_NORMAL), t.text_primary())],
            vec![
                Part::text(p.ui, from, theme::font(theme::FONT_SMALL), t.text_muted()),
                Part::Gap(6.0),
                Part::text(p.ui, "󰁔", theme::font(theme::FONT_SMALL), t.text_disabled()),
                Part::Gap(6.0),
                Part::text(p.ui, pending.release.version.clone(), theme::bold(theme::FONT_SMALL), t.green),
            ],
        );
    }

    if let Phase::Failed(why) = &u.phase {
        space(p, 8.0);
        ui::paragraph(p.ui, why, theme::font(theme::FONT_CAPTION), t.red);
    }

    space(p, 10.0);
    let (rect, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), 32.0), Sense::hover());
    let id = p.ui.scope_id().with("updates-action");
    let (label, enabled) = match &u.phase {
        Phase::Installing(name) => (format!("Installing {name}…"), false),
        Phase::Restarting => ("Restarting the bar…".to_owned(), false),
        Phase::Checking => ("Checking…".to_owned(), false),
        Phase::Failed(_) => ("Try again".to_owned(), true),
        Phase::Idle if u.pending.is_empty() => ("Check now".to_owned(), true),
        Phase::Idle => ("Update all".to_owned(), true),
    };
    let install = !u.pending.is_empty();
    let (fg, bg, hover) = if install { (t.on_accent, t.accent_fill, t.active_accent()) } else { (t.text_primary(), t.bg_hover(), t.bg_hover_strong()) };
    if super::buttons::wide_button(p, rect, id, &label, fg, bg, hover, enabled) {
        if install { updates::install() } else { updates::check() }
    }
}
