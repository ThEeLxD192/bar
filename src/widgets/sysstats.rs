//! CPU, RAM and GPU load; hovering shows temperatures and disks.

use super::Bar;
use crate::state::PopupKind;
use crate::theme;
use crate::ui;
use crate::ui::Cursor;
use crate::ui::Part;
use crate::ui::PillStyle;
use egui::Sense;

pub fn pct(v: Option<u32>) -> String {
    v.map(|v| format!("{v}%")).unwrap_or_else(|| "N/A".into())
}

pub fn pill(b: &mut Bar, c: &mut Cursor) {
    let t = b.t;
    let st = &b.s.stats;
    let mut parts = Vec::new();
    for (i, (icon, color, value)) in [("󰍛", t.blue, st.cpu), ("󰟜", t.mauve, st.ram), ("󰢮", t.green, st.gpu)].into_iter().enumerate() {
        if i > 0 {
            parts.push(Part::Gap(6.0));
        }
        parts.push(Part::text(b.ui, icon, theme::font(theme::ICON), color));
        parts.push(Part::Gap(3.0));
        parts.push(Part::text(b.ui, pct(value), theme::bold(theme::FONT_NORMAL), t.text_primary()));
    }
    let resp = ui::row_pill(c, b.ui, b.id("sysstats"), PillStyle::normal(&t), 6.0, parts, Sense::click());
    b.anchor(PopupKind::SysStats, resp.rect);
    b.hover(PopupKind::SysStats, resp.hovered());
    if resp.clicked() {
        crate::services::sysstats::refresh();
    }
}

/// Hover popup: loads with bars, temperatures, memory, disks, battery.
pub fn popup(p: &mut super::popup::Popup) {
    use crate::ui::Part;
    use super::popup::space;
    let t = p.t;
    let st = p.s.stats.clone();
    let temp_color = |v: Option<i32>, warm: i32, hot: i32| match v {
        None => t.text_disabled(),
        Some(v) if v >= hot => t.red,
        Some(v) if v >= warm => t.yellow,
        Some(_) => t.green,
    };
    let unit = |v: Option<String>, u: &str| v.map(|v| format!("{v}{u}")).unwrap_or_else(|| "N/A".into());
    let frac = |v: Option<u32>| v.unwrap_or(0) as f32 / 100.0;

    ui::line(p.ui, vec![Part::text(p.ui, "System Resources", theme::bold(theme::FONT_NORMAL), t.blue)]);
    space(p, 10.0);
    super::popup::separator(p);

    // StatSection: icon, label, value on the right, then the bar.
    let section = |p: &mut super::popup::Popup, icon: &str, icon_color, icon_size: f32, label: &str, value: String, value_color, bar: Option<f32>| {
        space(p, 10.0);
        let left = vec![
            Part::text(p.ui, icon, theme::font(icon_size), icon_color),
            Part::Gap(6.0),
            Part::text(p.ui, label, theme::font(theme::FONT_NORMAL), t.text_muted()),
        ];
        let right = if value.is_empty() { vec![] } else { vec![Part::text(p.ui, value, theme::bold(theme::FONT_NORMAL), value_color)] };
        ui::spread(p.ui, left, right);
        if let Some(v) = bar {
            space(p, 4.0);
            ui::progress_line(p.ui, &t, v, icon_color);
        }
    };
    section(
        p,
        "󰍛",
        t.blue,
        theme::ICON_LARGE,
        "CPU Load",
        format!("{} ({})", unit(st.cpu.map(|v| v.to_string()), "%"), unit(st.cpu_temp.map(|v| v.to_string()), "°C")),
        temp_color(st.cpu_temp, 60, 75),
        Some(frac(st.cpu)),
    );
    section(
        p,
        "󰢮",
        t.green,
        theme::ICON_LARGE,
        "GPU Load",
        format!("{} ({})", unit(st.gpu.map(|v| v.to_string()), "%"), unit(st.gpu_temp.map(|v| v.to_string()), "°C")),
        temp_color(st.gpu_temp, 70, 85),
        Some(frac(st.gpu)),
    );
    section(
        p,
        "󰟜",
        t.mauve,
        theme::ICON_LARGE,
        "Memory",
        format!("{} ({})", st.ram_used.clone().unwrap_or_else(|| "N/A".into()), unit(st.ram.map(|v| v.to_string()), "%")),
        t.mauve,
        Some(frac(st.ram)),
    );
    section(p, "󰋊", t.yellow, theme::ICON, "Storage", String::new(), t.yellow, None);
    for d in &st.disks {
        space(p, 3.0);
        let small = theme::font(theme::FONT_SMALL);
        let mount = ui::elide_middle(p.ui, &d.mount, small.clone(), 88.0);
        let (rect, _) = p.ui.allocate_exact_size(egui::vec2(p.ui.available_width(), crate::theme::px(theme::FONT_SMALL) * 1.3), Sense::hover());
        let painter = p.ui.painter();
        let y = rect.center().y;
        let g = painter.layout_no_wrap(mount, small.clone(), t.text_muted());
        painter.galley(egui::pos2(rect.left(), y - g.size().y / 2.0), g, t.text_muted());
        let pct = painter.layout_no_wrap(format!("{}%", d.percent), theme::bold(theme::FONT_SMALL), if d.percent >= 90 { t.red } else { t.yellow });
        let pct_x = rect.right() - pct.size().x;
        painter.galley(egui::pos2(pct_x, y - pct.size().y / 2.0), pct, t.yellow);
        let used = painter.layout_no_wrap(format!("{} / {}", d.used, d.total), small, t.text_primary());
        // Right-aligned in the room left of the 34 px percent column.
        let used_right = rect.right() - 34.0 - 5.0;
        painter.galley(egui::pos2(used_right - used.size().x, y - used.size().y / 2.0), used, t.text_primary());
    }
    if let Some((pct, status)) = &st.battery {
        let color = if *pct <= 15 { t.red } else { t.green };
        section(p, "󰁹", color, theme::ICON_LARGE, "Battery", format!("{pct}% · {status}"), color, Some(*pct as f32 / 100.0));
    }
}
