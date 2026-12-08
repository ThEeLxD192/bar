//! System tray icons; hidden while there are none. Left click activates an
//! item (or opens its menu if it is only a menu), middle click is its
//! secondary action, right click its menu.

use super::Bar;
use crate::services::tray;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::PillStyle;
use egui::CursorIcon;
use egui::PointerButton;
use egui::Rect;
use egui::Sense;
use egui::pos2;
use egui::vec2;

const ICON: f32 = 18.0;
const SPACING: f32 = 8.0;

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let items: Vec<&tray::Item> = b.s.tray.items.iter().filter(|i| i.status != "Passive").collect();
    if items.is_empty() {
        return;
    }
    let width = items.len() as f32 * ICON + (items.len() - 1) as f32 * SPACING + 16.0;
    let rect = c.take(width);
    ui::pill(b.ui, b.id("tray"), rect, PillStyle::normal(&t), Sense::hover());
    let mut x = rect.left() + 8.0;
    for item in items {
        let r = Rect::from_min_size(pos2(x, rect.center().y - ICON / 2.0), vec2(ICON, ICON));
        x += ICON + SPACING;
        let texture = if let Some(img) = &item.pixmap {
            Some(ui::texture(b.ui.ctx(), &format!("tray-{}", item.id), &format!("{:p}", Arc::as_ptr(img)), img))
        } else if !item.icon_theme_path.is_empty() {
            b.view.icons.get_with_path(b.ui.ctx(), &item.icon_name, std::path::Path::new(&item.icon_theme_path))
        } else {
            b.view.icons.get(b.ui.ctx(), &item.icon_name)
        };
        match texture {
            Some(tex) => ui::image_cover(b.ui.painter(), r, &tex, 0.0),
            None => ui::text_centered(b.ui.painter(), r.center(), "󰀻", crate::theme::font(crate::theme::ICON_SMALL), t.text_muted()),
        }
        let resp = b.ui.interact(r, b.id("tray-item").with(&item.id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let resp = if item.title.is_empty() { resp } else { resp.on_hover_text(&item.title) };
        let open_menu = |b: &mut Bar| {
            b.anchor(crate::state::PopupKind::TrayMenu, r);
            b.view.requests.push(super::Request::TrayMenu(item.id.clone()));
        };
        if resp.clicked_by(PointerButton::Primary) {
            if item.item_is_menu && item.menu.is_some() {
                open_menu(b);
            } else {
                tray::activate(item, "Activate", 0, 0);
            }
        } else if resp.clicked_by(PointerButton::Middle) {
            tray::activate(item, "SecondaryActivate", 0, 0);
        } else if resp.clicked_by(PointerButton::Secondary) {
            if item.menu.is_some() {
                open_menu(b);
            } else {
                tray::activate(item, "ContextMenu", 0, 0);
            }
        }
    }
}

use std::sync::Arc;

const MENU_ROW: f32 = 28.0;
const MENU_INDENT: f32 = 14.0;

/// Width the rows of `nodes` need (labels, marks, chevrons), with submenus
/// that are open.
/// Whether some entry of `nodes` shows a mark or an icon (else the column
/// is left out, as Qt does).
fn has_marks(nodes: &[crate::services::dbusmenu::Node]) -> bool {
    nodes.iter().any(|n| !n.toggle.is_empty() || !n.icon.is_empty())
}

fn menu_width(ui: &egui::Ui, nodes: &[crate::services::dbusmenu::Node], open: &[i32], depth: f32) -> f32 {
    let mut w: f32 = 0.0;
    let mark = if has_marks(nodes) { 18.0 + 6.0 } else { 0.0 };
    for n in nodes.iter().filter(|n| !n.separator) {
        let label = ui::galley(ui, &n.label, crate::theme::font(crate::theme::FONT_NORMAL), egui::Color32::WHITE);
        // Mark column 18, label, chevron 18, padding 10 each side.
        let chevron = if n.children.is_empty() { 0.0 } else { 12.0 + 18.0 };
        w = w.max(depth + 10.0 + mark + ui::width(&label) + chevron + 10.0);
        if open.contains(&n.id) {
            w = w.max(menu_width(ui, &n.children, open, depth + MENU_INDENT));
        }
    }
    w
}

fn menu_rows(p: &mut super::popup::Popup, menu: &crate::services::dbusmenu::Menu, nodes: &[crate::services::dbusmenu::Node], open: &mut Vec<i32>, depth: f32, id: egui::Id) {
    use crate::theme;
    let t = p.t;
    let marks = has_marks(nodes);
    for n in nodes {
        if n.separator {
            let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 9.0), Sense::hover());
            p.ui.painter().hline((r.left() + 6.0 + depth)..=(r.right() - 6.0), r.center().y, egui::Stroke::new(1.0, t.separator()));
            continue;
        }
        let has_children = !n.children.is_empty();
        let (r, resp) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), MENU_ROW), if n.enabled { Sense::click() } else { Sense::hover() });
        let hovered = n.enabled && resp.hovered();
        if n.enabled {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
        }
        let bg = ui::fade(p.ui, id.with(("bg", n.id)), hovered, egui::Color32::TRANSPARENT, t.bg_hover(), 0.1);
        p.ui.painter().rect_filled(r, 6.0, bg);
        let y = r.center().y;
        let x = r.left() + 10.0 + depth;
        let fg = if n.enabled { t.text_primary() } else { t.text_disabled() };
        // Mark: checkbox, radio, or the item's icon.
        let mark = Rect::from_center_size(pos2(x + 9.0, y), vec2(18.0, 18.0));
        match n.toggle.as_str() {
            "checkmark" => {
                let glyph = if n.checked { "󰄵" } else { "󰄱" };
                ui::text_centered(p.ui.painter(), mark.center(), glyph, theme::font(theme::ICON_SMALL), if n.checked { t.active_accent() } else { t.text_muted() });
            }
            "radio" => {
                let glyph = if n.checked { "󰐾" } else { "󰄰" };
                ui::text_centered(p.ui.painter(), mark.center(), glyph, theme::font(theme::ICON_SMALL), if n.checked { t.active_accent() } else { t.text_muted() });
            }
            _ if !n.icon.is_empty() => {
                if let Some(tex) = p.view.icons.get(p.ui.ctx(), &n.icon) {
                    ui::image_cover(p.ui.painter(), mark.shrink(1.0), &tex, 0.0);
                }
            }
            _ => {}
        }
        let label_x = if marks { mark.right() + 6.0 } else { x };
        let room = r.right() - 10.0 - if has_children { 18.0 + 12.0 } else { 0.0 } - label_x;
        let label = ui::elided(p.ui, &n.label, theme::font(theme::FONT_NORMAL), fg, room);
        p.ui.painter().galley(pos2(label_x, y - label.size().y / 2.0), label, fg);
        let expanded = open.contains(&n.id);
        if has_children {
            let chevron = if expanded { "󰅀" } else { "󰅂" };
            ui::text_centered(p.ui.painter(), pos2(r.right() - 10.0 - 9.0, y), chevron, theme::font(theme::FONT_SMALL), t.text_muted());
        }
        if n.enabled && resp.clicked() {
            if has_children {
                if expanded {
                    open.retain(|i| *i != n.id);
                } else {
                    open.push(n.id);
                }
            } else {
                crate::services::dbusmenu::clicked(menu, n.id);
                p.close();
            }
        }
        if has_children && expanded {
            menu_rows(p, menu, &n.children, open, depth + MENU_INDENT, id);
        }
    }
}

/// A tray item's menu; submenus open in place, below their entry.
pub fn menu_popup(p: &mut super::popup::Popup) {
    let t = p.t;
    let Some(menu) = p.s.tray_menu.clone() else {
        let text = if p.s.tray_menu_failed { "No menu" } else { "Loading…" };
        let g = ui::galley(p.ui, text, crate::theme::font(crate::theme::FONT_SMALL), t.text_disabled());
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), MENU_ROW), Sense::hover());
        p.ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, t.text_disabled());
        return;
    };
    let id = egui::Id::unique(("tray-menu", &menu.item));
    let mut open: Vec<i32> = p.ui.ctx().data(|d| d.get_temp(id)).unwrap_or_default();
    if menu.root.children.is_empty() {
        let g = ui::galley(p.ui, "Empty menu", crate::theme::font(crate::theme::FONT_SMALL), t.text_disabled());
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), MENU_ROW), Sense::hover());
        p.ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, t.text_disabled());
    }
    let width = menu_width(p.ui, &menu.root.children, &open, 0.0).clamp(160.0, 420.0) + 2.0 * 6.0;
    p.view.want_width = Some(width);
    // Long menus (a list of updates) scroll within the screen.
    let max = p.view.max_height - 2.0 * super::popup::padding(crate::state::PopupKind::TrayMenu);
    egui::ScrollArea::vertical().max_height(max).auto_shrink([false, true]).show(p.ui, |ui| {
        ui.style_mut().spacing.item_spacing = vec2(0.0, 0.0);
        let mut inner = super::popup::Popup { ui, s: p.s, t: p.t, view: p.view };
        menu_rows(&mut inner, &menu, &menu.root.children, &mut open, 0.0, id);
    });
    p.ui.ctx().data_mut(|d| d.insert_temp(id, open));
}
