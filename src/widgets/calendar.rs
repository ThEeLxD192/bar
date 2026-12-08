//! The calendar popup (CalendarPopup.qml, DayReminders.qml,
//! ReminderForm.qml): a month, the selected day's reminders, and the form
//! to add or change one. Ringing alarms show on top, to snooze or stop.

use super::popup::Popup;
use super::popup::separator;
use super::popup::space;
use crate::services::reminders;
use crate::services::reminders::Cmd;
use crate::services::reminders::Reminder;
use crate::theme;
use crate::ui;
use chrono::Datelike;
use chrono::Local;
use chrono::NaiveDate;
use egui::Color32;
use egui::CursorIcon;
use egui::Key;
use egui::Modifiers;
use egui::Rect;
use egui::Sense;
use egui::pos2;
use egui::vec2;

#[derive(Clone)]
struct Form {
    editing: String,
    title: String,
    time: String,
    kind: String,
    repeat: String,
    target: NaiveDate,
    original: NaiveDate,
    time_error: bool,
    /// Which field takes the focus next frame: 1 title, 2 time.
    focus: u8,
}

#[derive(Clone)]
struct Cal {
    today: NaiveDate,
    /// First day of the month shown.
    shown: NaiveDate,
    selected: NaiveDate,
    picking_month: bool,
    picker_year: i32,
    wheel: f32,
    form: Option<Form>,
}

impl Cal {
    fn new() -> Self {
        let today = Local::now().date_naive();
        Cal { today, shown: today.with_day(1).unwrap(), selected: today, picking_month: false, picker_year: today.year(), wheel: 0.0, form: None }
    }

    fn add_months(&mut self, n: i32) {
        let m = self.shown.year() * 12 + self.shown.month0() as i32 + n;
        self.shown = NaiveDate::from_ymd_opt(m.div_euclid(12), m.rem_euclid(12) as u32 + 1, 1).unwrap();
    }

    fn step(&mut self, forward: bool) {
        if self.picking_month {
            self.picker_year += if forward { 1 } else { -1 };
        } else {
            self.add_months(if forward { 1 } else { -1 });
        }
    }

    fn select(&mut self, day: NaiveDate) {
        self.selected = day;
        if (day.year(), day.month()) != (self.shown.year(), self.shown.month()) {
            self.shown = day.with_day(1).unwrap();
        }
        if let Some(f) = &mut self.form {
            f.target = day;
        }
    }
}

fn default_time(day: NaiveDate) -> String {
    let now = Local::now();
    if day != now.date_naive() {
        return "09:00".into();
    }
    format!("{:02}:00", (now.format("%H").to_string().parse::<u32>().unwrap_or(0) + 1) % 24)
}

fn start_form(cal: &mut Cal, r: Option<&Reminder>) {
    let target = r.and_then(|r| reminders::parse_date(&r.date)).unwrap_or(cal.selected);
    cal.form = Some(Form {
        editing: r.map(|r| r.id.clone()).unwrap_or_default(),
        title: r.map(|r| r.title.clone()).unwrap_or_default(),
        time: r.map(|r| r.time.clone()).unwrap_or_else(|| default_time(cal.selected)),
        kind: r.map(|r| r.kind.clone()).unwrap_or_else(|| "reminder".into()),
        repeat: r.map(|r| r.repeat.clone()).unwrap_or_else(|| "none".into()),
        target,
        original: target,
        time_error: false,
        focus: 1,
    });
}

fn shift_time(f: &mut Form, minutes: i32) {
    let time = Some(reminders::normalize_time(&f.time)).filter(|t| !t.is_empty()).unwrap_or_else(|| default_time(f.target));
    f.time = crate::services::nightlight::shift_time(&time, minutes);
}

/// Saves the form; false if a field is wrong (it then takes the focus).
fn submit(f: &mut Form) -> bool {
    let time = reminders::normalize_time(&f.time);
    if time.is_empty() {
        f.time_error = true;
        f.focus = 2;
        return false;
    }
    if f.title.trim().is_empty() {
        f.focus = 1;
        return false;
    }
    let fields = reminders::Fields { title: f.title.clone(), date: reminders::date_key(f.target), time, kind: f.kind.clone(), repeat: f.repeat.clone() };
    reminders::send(if f.editing.is_empty() { Cmd::Add(fields) } else { Cmd::Update(f.editing.clone(), fields) });
    true
}

/// A square glyph button (IconButton.qml): returns its response.
fn icon_button(p: &mut Popup, rect: Rect, id: egui::Id, icon: &str, points: f32, color: Color32, hover_color: Color32, bg: Color32) -> egui::Response {
    let t = p.t;
    let resp = p.ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let fill = ui::fade(p.ui, id.with("bg"), resp.hovered(), bg, t.bg_hover(), 0.1);
    p.ui.painter().rect_filled(rect, 6.0, fill);
    ui::text_centered(p.ui.painter(), rect.center(), icon, theme::font(points), if resp.hovered() { hover_color } else { color });
    resp
}

pub fn popup(p: &mut Popup) {
    let t = p.t;
    let id = egui::Id::unique("calendar-popup");
    let ctx = p.ui.ctx().clone();
    let mut cal: Cal = ctx.data(|d| d.get_temp(id)).unwrap_or_else(Cal::new);
    let rem = p.s.reminders.clone();
    let now = Local::now().date_naive();
    if now != cal.today {
        cal.today = now;
    }

    // Ringing alarms.
    for alarm in &rem.ringing {
        let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 32.0), Sense::hover());
        p.ui.painter().rect(r, 8.0, theme::alpha(t.yellow, 0.15), egui::Stroke::new(1.0, t.yellow), egui::StrokeKind::Inside);
        let y = r.center().y;
        let icon = ui::galley(p.ui, "󰀠", theme::font(theme::ICON_SMALL), t.yellow);
        let iw = ui::width(&icon);
        p.ui.painter().galley(pos2(r.left() + 8.0, y - icon.size().y / 2.0), icon, t.yellow);
        let stop = Rect::from_min_size(pos2(r.right() - 4.0 - 26.0, y - 12.0), vec2(26.0, 24.0));
        let snooze = stop.translate(vec2(-30.0, 0.0));
        let title_x = r.left() + 8.0 + iw + 4.0;
        let title = ui::elided(p.ui, &alarm.title, theme::bold(theme::FONT_SMALL), t.text_primary(), snooze.left() - 4.0 - title_x);
        p.ui.painter().galley(pos2(title_x, y - title.size().y / 2.0), title, t.text_primary());
        if icon_button(p, snooze, id.with(("snooze", &alarm.key)), "󰒲", theme::ICON_SMALL, t.text_primary(), t.text_primary(), Color32::TRANSPARENT).clicked() {
            reminders::send(Cmd::Snooze(alarm.key.clone()));
        }
        if icon_button(p, stop, id.with(("stop", &alarm.key)), "󰅖", theme::ICON_SMALL, t.text_primary(), t.red, Color32::TRANSPARENT).clicked() {
            reminders::send(Cmd::Stop(alarm.key.clone()));
        }
        space(p, 10.0);
    }

    // Header: month and year (opens the month picker), today, ‹ ›.
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), Sense::hover());
    let y = row.center().y;
    let next = Rect::from_min_size(pos2(row.right() - 24.0, row.top()), vec2(24.0, 24.0));
    let prev = next.translate(vec2(-30.0, 0.0));
    let today = prev.translate(vec2(-30.0, 0.0));
    let label = if cal.picking_month { cal.picker_year.to_string() } else { cal.shown.format("%B %Y").to_string() };
    let title = ui::galley(p.ui, &label, theme::bold(theme::FONT_MEDIUM), Color32::PLACEHOLDER);
    let chevron = ui::galley(p.ui, if cal.picking_month { "󰅃" } else { "󰅀" }, theme::font(theme::FONT_SMALL), Color32::PLACEHOLDER);
    let title_rect = Rect::from_min_size(pos2(row.left(), row.top()), vec2(title.size().x + 6.0 + ui::width(&chevron), 24.0));
    let tr = p.ui.interact(title_rect, id.with("title"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let lit = tr.hovered() || cal.picking_month;
    let title_color = ui::fade(p.ui, id.with("title-color"), lit, t.text_primary(), t.mauve, 0.1);
    let tw = title.size().x;
    p.ui.painter().galley(pos2(row.left(), y - title.size().y / 2.0), title, title_color);
    p.ui.painter().galley(pos2(row.left() + tw + 6.0, y - chevron.size().y / 2.0), chevron, if lit { t.mauve } else { t.text_muted() });
    if tr.clicked() {
        cal.picker_year = cal.shown.year();
        cal.picking_month = !cal.picking_month;
    }
    if icon_button(p, today, id.with("today"), "󰃭", theme::ICON_SMALL, t.mauve, t.mauve, Color32::TRANSPARENT).clicked() {
        cal = Cal::new();
    }
    if icon_button(p, prev, id.with("prev"), "󰅁", theme::ICON_MEDIUM, t.text_primary(), t.text_primary(), Color32::TRANSPARENT).clicked() {
        cal.step(false);
    }
    if icon_button(p, next, id.with("next"), "󰅂", theme::ICON_MEDIUM, t.text_primary(), t.text_primary(), Color32::TRANSPARENT).clicked() {
        cal.step(true);
    }
    space(p, 10.0);
    separator(p);
    space(p, 10.0);

    // The month (or the month picker, as tall).
    let width = p.ui.available_width();
    let weekday_h = theme::px(theme::FONT_SMALL) * 1.35;
    let grid_h = 6.0 * 28.0 + 5.0 * 4.0;
    let days_h = weekday_h + 10.0 + grid_h;
    let (area, area_resp) = p.ui.allocate_exact_size(vec2(width, days_h), Sense::hover());
    if area_resp.hovered() || p.ui.rect_contains_pointer(area) {
        cal.wheel += ui::wheel(p.ui);
        while cal.wheel >= 1.0 {
            cal.wheel -= 1.0;
            cal.step(false);
        }
        while cal.wheel <= -1.0 {
            cal.wheel += 1.0;
            cal.step(true);
        }
    }
    if !cal.picking_month {
        let col_w = width / 7.0;
        let monday = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        for i in 0..7 {
            let name = (monday + chrono::Duration::days(i)).format("%a").to_string();
            let c = pos2(area.left() + col_w * (i as f32 + 0.5), area.top() + weekday_h / 2.0);
            ui::text_centered(p.ui.painter(), c, &name, theme::bold(theme::FONT_SMALL), t.mauve);
        }
        let first = cal.shown;
        let lead = first.weekday().num_days_from_monday() as i64;
        let start = first - chrono::Duration::days(lead);
        let cell_w = (width - 6.0 * 4.0) / 7.0;
        let top = area.top() + weekday_h + 10.0;
        for i in 0..42 {
            let day = start + chrono::Duration::days(i);
            let (r, c) = (i / 7, i % 7);
            let cell = Rect::from_min_size(pos2(area.left() + c as f32 * (cell_w + 4.0), top + r as f32 * 32.0), vec2(cell_w, 28.0));
            let resp = p.ui.interact(cell, id.with(("day", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let is_today = day == cal.today;
            let in_month = day.month() == first.month();
            let selected = day == cal.selected;
            let idle = if resp.hovered() { t.bg_hover() } else { Color32::TRANSPARENT };
            let bg = if is_today { t.accent_fill } else { ui::fade(p.ui, resp.id.with("bg"), resp.hovered(), Color32::TRANSPARENT, idle, 0.1) };
            p.ui.painter().rect_filled(cell, 6.0, bg);
            if selected && !is_today {
                p.ui.painter().rect_stroke(cell, 6.0, egui::Stroke::new(1.0, t.active_accent()), egui::StrokeKind::Inside);
            }
            let font = if is_today { theme::bold(theme::FONT_SMALL) } else { theme::font(theme::FONT_SMALL) };
            let color = if is_today { t.text_dark() } else if in_month { t.text_primary() } else { t.text_disabled() };
            ui::text_centered(p.ui.painter(), cell.center(), &day.day().to_string(), font, color);
            let items = reminders::on(&rem.list, day);
            if !items.is_empty() {
                let dot = if is_today { t.text_dark() } else if items.iter().any(|r| r.is_alarm()) { t.yellow } else { t.mauve };
                let dot = if in_month || is_today { dot } else { theme::alpha(dot, 0.5) };
                p.ui.painter().circle_filled(pos2(cell.center().x, cell.bottom() - 4.0), 2.0, dot);
            }
            if resp.clicked() {
                cal.select(day);
            }
        }
    } else {
        let cw = (width - 2.0 * 6.0) / 3.0;
        let ch = (days_h - 3.0 * 6.0) / 4.0;
        for m in 0..12u32 {
            let (r, c) = (m / 3, m % 3);
            let cell = Rect::from_min_size(pos2(area.left() + c as f32 * (cw + 6.0), area.top() + r as f32 * (ch + 6.0)), vec2(cw, ch));
            let resp = p.ui.interact(cell, id.with(("month", m)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let current = cal.picker_year == cal.today.year() && m == cal.today.month0();
            let displayed = cal.picker_year == cal.shown.year() && m == cal.shown.month0();
            let bg = if current { t.accent_fill } else if resp.hovered() { t.bg_hover() } else { Color32::TRANSPARENT };
            p.ui.painter().rect_filled(cell, 8.0, bg);
            if displayed && !current {
                p.ui.painter().rect_stroke(cell, 8.0, egui::Stroke::new(1.0, t.active_accent()), egui::StrokeKind::Inside);
            }
            let name = NaiveDate::from_ymd_opt(2024, m + 1, 1).unwrap().format("%b").to_string();
            let font = if current || displayed { theme::bold(theme::FONT_NORMAL) } else { theme::font(theme::FONT_NORMAL) };
            ui::text_centered(p.ui.painter(), cell.center(), &name, font, if current { t.text_dark() } else { t.text_primary() });
            if resp.clicked() {
                cal.shown = NaiveDate::from_ymd_opt(cal.picker_year, m + 1, 1).unwrap();
                cal.picking_month = false;
            }
        }
    }
    space(p, 10.0);
    separator(p);
    space(p, 10.0);
    day_reminders(p, &mut cal, &rem, id);
    ctx.data_mut(|d| d.insert_temp(id, cal));
}

/// The selected day: its reminders, + to add one, the form.
fn day_reminders(p: &mut Popup, cal: &mut Cal, rem: &reminders::Reminders, id: egui::Id) {
    let t = p.t;
    let day = cal.selected;
    let items = reminders::on(&rem.list, day);
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 24.0), Sense::hover());
    let adding = cal.form.as_ref().is_some_and(|f| f.editing.is_empty());
    let show_add = rem.writable && !adding;
    let label = day.format("%A %-d %B").to_string();
    let room = row.width() - if show_add { 30.0 } else { 0.0 };
    let g = ui::elided(p.ui, &label, theme::bold(theme::FONT_SMALL), t.text_primary(), room);
    p.ui.painter().galley(pos2(row.left(), row.center().y - g.size().y / 2.0), g, t.text_primary());
    if show_add {
        let r = Rect::from_min_size(pos2(row.right() - 24.0, row.top()), vec2(24.0, 24.0));
        if icon_button(p, r, id.with("add"), "󰐕", theme::ICON_SMALL, t.mauve, t.mauve, Color32::TRANSPARENT).clicked() {
            start_form(cal, None);
        }
    }
    if !rem.error.is_empty() {
        space(p, 4.0);
        ui::paragraph(p.ui, &rem.error, theme::font(theme::FONT_CAPTION), t.red);
    }
    if items.is_empty() && cal.form.is_none() {
        space(p, 4.0);
        ui::line(p.ui, vec![ui::Part::text(p.ui, "Nothing on this day", theme::font(theme::FONT_SMALL), t.text_disabled())]);
        space(p, 2.0);
    }
    for r in &items {
        space(p, 4.0);
        let (rect, resp) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 26.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let editing = cal.form.as_ref().is_some_and(|f| f.editing == r.id);
        let bg = if editing { t.bg_active() } else if resp.hovered() { t.bg_hover() } else { Color32::TRANSPARENT };
        p.ui.painter().rect_filled(rect, 6.0, bg);
        let done = r.done();
        let y = rect.center().y;
        let icon_color = if done { t.text_disabled() } else if r.is_alarm() { t.yellow } else { t.mauve };
        let icon = ui::galley(p.ui, if r.is_alarm() { "󰀠" } else { "󰂚" }, theme::font(theme::ICON_SMALL), icon_color);
        let mut x = rect.left() + 6.0;
        let iw = ui::width(&icon);
        p.ui.painter().galley(pos2(x, y - icon.size().y / 2.0), icon, icon_color);
        x += iw + 6.0;
        let time = ui::galley(p.ui, &r.time, theme::bold(theme::FONT_SMALL), if done { t.text_disabled() } else { t.text_muted() });
        let tw = time.size().x;
        p.ui.painter().galley(pos2(x, y - time.size().y / 2.0), time, t.text_muted());
        x += tw + 6.0;
        let close = Rect::from_min_size(pos2(rect.right() - 2.0 - 22.0, y - 11.0), vec2(22.0, 22.0));
        let mut right = close.left() - 6.0;
        if r.repeat != "none" {
            let g = ui::galley(p.ui, format!("󰑖 {}", reminders::repeat_label(&r.repeat)), theme::font(theme::FONT_CAPTION), t.text_disabled());
            right -= g.size().x;
            p.ui.painter().galley(pos2(right, y - g.size().y / 2.0), g, t.text_disabled());
            right -= 6.0;
        }
        let title = ui::elided(p.ui, &r.title, theme::font(theme::FONT_SMALL), if done { t.text_disabled() } else { t.text_primary() }, right - x);
        let title_rect = Rect::from_min_size(pos2(x, y - title.size().y / 2.0), title.size());
        p.ui.painter().galley(title_rect.min, title, t.text_primary());
        if done {
            p.ui.painter().hline(title_rect.x_range(), title_rect.center().y, egui::Stroke::new(1.0, t.text_disabled()));
        }
        let x_resp = p.ui.interact(close, resp.id.with("x"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() || x_resp.hovered() {
            if x_resp.hovered() {
                p.ui.painter().rect_filled(close, 4.0, t.bg_hover());
            }
            ui::text_centered(p.ui.painter(), close.center(), "󰅖", theme::font(theme::FONT_SMALL), if x_resp.hovered() { t.red } else { t.text_disabled() });
        }
        if x_resp.clicked() {
            if editing {
                cal.form = None;
            }
            reminders::send(Cmd::Remove(r.id.clone()));
        } else if resp.clicked() {
            start_form(cal, Some(r));
        }
    }
    if cal.form.is_some() {
        space(p, 6.0);
        form(p, cal, id);
    }
}

/// The form: title, time, kind, repeat, save and cancel.
fn form(p: &mut Popup, cal: &mut Cal, id: egui::Id) {
    let t = p.t;
    let Some(f) = cal.form.as_mut() else { return };
    let focus = std::mem::take(&mut f.focus);
    let title_id = id.with("form-title");
    let time_id = id.with("form-time");
    let ctx = p.ui.ctx().clone();
    let title_focused = ctx.memory(|m| m.has_focus(title_id));
    let time_focused = ctx.memory(|m| m.has_focus(time_id));

    // Keys: Enter saves, Escape closes the form (not the popup), Tab moves,
    // ↑↓ in the time field shift it 5 minutes.
    let mut close_form = false;
    if title_focused || time_focused {
        if ui::take_key(p.ui, Modifiers::NONE, Key::Escape) {
            close_form = true;
        }
        if ui::take_key(p.ui, Modifiers::NONE, Key::Enter) && submit(f) {
            close_form = true;
        }
        if ui::take_key(p.ui, Modifiers::NONE, Key::Tab) || ui::take_key(p.ui, Modifiers::SHIFT, Key::Tab) {
            f.focus = if title_focused { 2 } else { 1 };
        }
    }
    if time_focused {
        if ui::take_key(p.ui, Modifiers::NONE, Key::ArrowUp) {
            shift_time(f, 5);
        }
        if ui::take_key(p.ui, Modifiers::NONE, Key::ArrowDown) {
            shift_time(f, -5);
        }
    }

    // Title.
    let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 28.0), Sense::hover());
    p.ui.painter().rect(r, 6.0, t.bg_widget(), egui::Stroke::new(1.0, if title_focused { t.active_accent() } else { t.separator() }), egui::StrokeKind::Inside);
    let hint = if f.kind == "alarm" { "Alarm name…" } else { "Reminder…" };
    let resp = field(p, r.shrink2(vec2(8.0, 0.0)), title_id, &mut f.title, hint, theme::font(theme::FONT_SMALL), t.text_primary(), egui::Align2::LEFT_CENTER, 120);
    if focus == 1 {
        resp.request_focus();
    }
    space(p, 6.0);

    // Time, kind, repeat, save, cancel.
    let (row, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), 26.0), Sense::hover());
    let time_rect = Rect::from_min_size(row.min, vec2(52.0, 26.0));
    let border = if f.time_error { t.red } else if time_focused { t.active_accent() } else { t.separator() };
    p.ui.painter().rect(time_rect, 6.0, t.bg_widget(), egui::Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let before = f.time.clone();
    let time_color = if f.time_error { t.red } else { t.text_primary() };
    let resp = field(p, time_rect, time_id, &mut f.time, "", theme::bold(theme::FONT_SMALL), time_color, egui::Align2::CENTER_CENTER, 5);
    if f.time != before {
        f.time_error = false;
    }
    if focus == 2 {
        resp.request_focus();
    }
    if resp.lost_focus() {
        let n = reminders::normalize_time(&f.time);
        if !n.is_empty() {
            f.time = n;
        }
    }
    if p.ui.rect_contains_pointer(time_rect) {
        let w = ui::wheel(p.ui);
        if w != 0.0 {
            shift_time(f, if w > 0.0 { 15 } else { -15 });
        }
    }
    let kind_rect = Rect::from_min_size(pos2(time_rect.right() + 4.0, row.top()), vec2(26.0, 26.0));
    let cancel_rect = Rect::from_min_size(pos2(row.right() - 22.0, row.top()), vec2(22.0, 26.0));
    let save_rect = Rect::from_min_size(pos2(cancel_rect.left() - 4.0 - 26.0, row.top()), vec2(26.0, 26.0));
    let repeat_rect = Rect::from_min_max(pos2(kind_rect.right() + 4.0, row.top()), pos2(save_rect.left() - 4.0, row.bottom()));
    let alarm = f.kind == "alarm";
    let (kind_icon, kind_color) = if alarm { ("󰀠", t.yellow) } else { ("󰂚", t.mauve) };
    let kind_resp = {
        let resp = p.ui.interact(kind_rect, id.with("form-kind"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        p.ui.painter().rect_filled(kind_rect, 6.0, if resp.hovered() { t.bg_hover() } else { t.bg_widget() });
        ui::text_centered(p.ui.painter(), kind_rect.center(), kind_icon, theme::font(theme::ICON_SMALL), kind_color);
        resp
    };
    if kind_resp.clicked() {
        f.kind = if alarm { "reminder".into() } else { "alarm".into() };
    }
    let rep = p.ui.interact(repeat_rect, id.with("form-repeat"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    p.ui.painter().rect_filled(repeat_rect, 6.0, if rep.hovered() { t.bg_hover() } else { t.bg_widget() });
    let once = f.repeat == "none";
    let parts = vec![
        ui::Part::text(p.ui, if once { "󰑗" } else { "󰑖" }, theme::font(theme::FONT_SMALL), if once { t.text_disabled() } else { t.mauve }),
        ui::Part::Gap(4.0),
        ui::Part::text(p.ui, reminders::repeat_label(&f.repeat), theme::font(theme::FONT_SMALL), if once { t.text_muted() } else { t.text_primary() }),
    ];
    let w = ui::row_width(&parts);
    ui::paint_row(p.ui.painter(), repeat_rect.center().x - w / 2.0, repeat_rect.center().y, parts);
    let modes = reminders::REPEAT_MODES;
    let step = |f: &mut Form, forward: bool| {
        let i = modes.iter().position(|m| *m == f.repeat).unwrap_or(0) as i32 + if forward { 1 } else { -1 };
        f.repeat = modes[i.rem_euclid(modes.len() as i32) as usize].into();
    };
    if rep.clicked() {
        step(f, true);
    }
    if rep.secondary_clicked() {
        step(f, false);
    }
    if rep.hovered() {
        let w = ui::wheel(p.ui);
        if w != 0.0 {
            step(f, w < 0.0);
        }
    }
    if icon_button(p, save_rect, id.with("form-save"), "󰄬", theme::ICON_SMALL, t.green, t.green, t.bg_widget()).clicked() && submit(f) {
        close_form = true;
    }
    if icon_button(p, cancel_rect, id.with("form-cancel"), "󰅖", theme::ICON_SMALL, t.text_muted(), t.red, Color32::TRANSPARENT).clicked() {
        close_form = true;
    }
    space(p, 6.0);

    // Where it goes: the selected day, picked in the month above.
    let moved = !f.editing.is_empty() && f.target != f.original;
    let fmt = if f.target.year() == Local::now().year() { "%a %-d %b" } else { "%a %-d %b %Y" };
    let target = format!("{}{}", if f.repeat == "none" { "On " } else { "Starts " }, f.target.format(fmt));
    let color = if moved { t.mauve } else { t.text_muted() };
    let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), theme::px(theme::FONT_SMALL) * 1.35), Sense::hover());
    let parts = vec![
        ui::Part::text(p.ui, "󰃭", theme::font(theme::FONT_SMALL), color),
        ui::Part::Gap(4.0),
        ui::Part::text(p.ui, target, if moved { theme::bold(theme::FONT_SMALL) } else { theme::font(theme::FONT_SMALL) }, color),
        ui::Part::Gap(4.0),
    ];
    let used = ui::row_width(&parts);
    ui::paint_row(p.ui.painter(), r.left(), r.center().y, parts);
    let hint = ui::elided(p.ui, "· pick a day to change", theme::font(theme::FONT_CAPTION), t.text_disabled(), r.width() - used);
    p.ui.painter().galley(pos2(r.left() + used, r.center().y - hint.size().y / 2.0), hint, t.text_disabled());
    space(p, 6.0);
    let footer = format!("{} · ↵ save", if f.kind == "alarm" { "Alarm: sound, stays until closed" } else { "Reminder: a notification" });
    let g = ui::elided(p.ui, &footer, theme::font(theme::FONT_CAPTION), t.text_disabled(), p.ui.available_width());
    let (r, _) = p.ui.allocate_exact_size(vec2(p.ui.available_width(), g.size().y), Sense::hover());
    p.ui.painter().galley(r.min, g, t.text_disabled());

    if close_form {
        cal.form = None;
    }
}

/// A bare text field in `rect` (the form draws its frame).
#[allow(clippy::too_many_arguments)]
fn field(p: &mut Popup, rect: Rect, id: egui::Id, text: &mut String, hint: &str, font: egui::FontId, color: Color32, align: egui::Align2, max: usize) -> egui::Response {
    let t = p.t;
    let mut child = p.ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let style = child.style_mut();
    style.visuals.selection.bg_fill = t.accent_fill;
    style.visuals.selection.stroke = egui::Stroke::new(1.0, t.text_dark());
    style.visuals.text_cursor.stroke = egui::Stroke::new(1.5, t.text_primary());
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .font(font)
        .text_color(color)
        .hint_text(egui::RichText::new(hint).color(t.text_disabled()))
        .char_limit(max)
        .desired_width(rect.width())
        .align(align);
    child.put(rect, edit)
}
