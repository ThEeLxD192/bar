//! Network pill: the connection's kind (and Wi-Fi signal) as a glyph;
//! hovering shows the details, a click reads the state again.

use super::Bar;
use crate::services::network::NetType;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::PillStyle;
use egui::Sense;

pub fn glyph(kind: NetType, signal: u8) -> &'static str {
    match kind {
        NetType::Eth => "󰈀",
        NetType::Vpn => "󰖂",
        NetType::Other => "󰛳",
        NetType::Wifi => match signal {
            80.. => "󰤨",
            60.. => "󰤥",
            40.. => "󰤢",
            20.. => "󰤟",
            _ => "󰤯",
        },
        NetType::Disconnected => "󰤮",
    }
}

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let net = &b.s.net;
    let rect = c.take(32.0);
    let resp = ui::pill(b.ui, b.id("network"), rect, PillStyle::normal(&t), Sense::click());
    let color = if net.kind == NetType::Disconnected { t.red } else { t.green };
    ui::text_centered(b.ui.painter(), rect.center(), glyph(net.kind, net.signal), theme::font(theme::ICON), color);
    b.anchor(PopupKind::Network, rect);
    b.hover(PopupKind::Network, resp.hovered());
    if resp.clicked() {
        crate::services::network::refresh();
    }
}

/// Hover popup: connection, address and transfer rates.
pub fn popup(p: &mut super::popup::Popup) {
    use crate::ui::Part;
    let t = p.t;
    let net = &p.s.net;
    let disconnected = net.kind == NetType::Disconnected;
    let icon = match net.kind {
        NetType::Wifi => "󰤨",
        k => glyph(k, 0),
    };
    ui::line(p.ui, vec![
        Part::text(p.ui, icon, theme::font(theme::FONT_LARGE), if disconnected { t.red } else { t.green }),
        Part::Gap(8.0),
        Part::text(p.ui, if disconnected { "Disconnected" } else { "Network Connection" }, theme::bold(theme::FONT_MEDIUM), t.text_primary()),
    ]);
    super::popup::space(p, 8.0);
    super::popup::separator(p);
    super::popup::space(p, 8.0);
    let kind = match net.kind {
        NetType::Wifi => "Wi-Fi",
        NetType::Eth => "Ethernet",
        NetType::Vpn => "VPN",
        NetType::Other => "Other",
        NetType::Disconnected => "Disconnected",
    };
    let mut rows: Vec<(&str, String, egui::Color32)> = vec![("Type:", kind.into(), t.text_primary())];
    if !disconnected {
        let label = if net.kind == NetType::Wifi { "Network:" } else { "Connection:" };
        rows.push((label, if net.name.is_empty() { "N/A".into() } else { net.name.clone() }, t.text_primary()));
    }
    if net.kind == NetType::Wifi {
        rows.push(("Signal:", format!("{}%", net.signal), t.blue));
    }
    rows.push(("IP:", if net.ip.is_empty() { "No IP".into() } else { net.ip.clone() }, t.yellow));
    rows.push(("Download:", net.download.clone().unwrap_or_else(|| "—".into()), t.blue));
    rows.push(("Upload:", net.upload.clone().unwrap_or_else(|| "—".into()), t.mauve));
    for (i, (label, value, color)) in rows.into_iter().enumerate() {
        if i > 0 {
            super::popup::space(p, 4.0);
        }
        ui::info_row(p.ui, &t, label, &value, color, 90.0);
    }
}
