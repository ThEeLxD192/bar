//! The Hyprland bar: one layer-shell surface per monitor, drawn with egui
//! (egui-wayland), fed by services that follow D-Bus, Hyprland's socket and
//! files instead of polling scripts. The Quickshell bar, rewritten.
//!
//!   bar                 run the bar
//!   bar --overlay       run it without reserving space (next to another bar)
//!   bar <target> <fn>   call the running bar (`bar screenshot toggle`), as
//!                       `qs ipc call` did

// The migration is in progress: parts used by popups to come.
#![allow(dead_code)]

mod services;
mod state;
mod theme;
mod ui;
mod widgets;

use egui_wayland::Application;
use egui_wayland::EguiSurfaceState;
use egui_wayland::WaylandEvent;
use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::Anchor;
use smithay_client_toolkit::shell::wlr_layer::KeyboardInteractivity;
use smithay_client_toolkit::shell::wlr_layer::Layer;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use state::Hub;
use state::PopupKind;
use state::LoopEvent;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use theme::Theme;

/// An open popup: a layer surface under its pill, on its bar's monitor.
struct PopupSurface {
    kind: PopupKind,
    output: WlOutput,
    surface: EguiSurfaceState<LayerSurface>,
    view: widgets::popup::PopupView,
    /// Ends on a click outside (click popups).
    grab: Option<egui_wayland::FocusGrab>,
    width: u32,
    height: u32,
    configured: bool,
    pointer_inside: bool,
    /// Opened by a click or by IPC: stays until a click outside, even if
    /// it is a hover popup.
    pinned: bool,
}

/// The shortcuts sheet: a full-screen layer on the focused monitor.
struct CheatsheetSurface {
    surface: EguiSurfaceState<LayerSurface>,
    view: widgets::cheatsheet::CheatsheetView,
    configured: bool,
}

struct BarSurface {
    output: WlOutput,
    surface: EguiSurfaceState<LayerSurface>,
    view: widgets::BarView,
    configured: bool,
}

fn until_next_minute() -> Duration {
    let now = chrono::Local::now();
    let ms = 60_000 - (now.timestamp_millis().rem_euclid(60_000)) as u64;
    Duration::from_millis(ms.max(1))
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,usvg=error")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let overlay = args.iter().any(|a| a == "--overlay");
    let snapshot = args.iter().position(|a| a == "--snapshot").and_then(|i| args.get(i + 1).cloned());

    if matches!(args.first().map(String::as_str), Some("-V" | "--version")) {
        println!("bar {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.first().map(String::as_str) == Some("ipc") {
        std::process::exit(services::ipc::call(&args[1..]));
    }

    let (tx, rx) = std::sync::mpsc::channel::<LoopEvent>();
    let hub = Hub::new(tx.clone());
    // The bar in charge: not a test copy next to Quickshell (--overlay) nor
    // a snapshot. Only it fires reminders and rings alarms.
    let primary = !overlay && snapshot.is_none() && !args.iter().any(|a| a == "--snapshot-popup");
    // One bar in charge: a second would draw over the first and ring every
    // alarm twice. Its IPC socket answering means it is running.
    if primary && std::os::unix::net::UnixStream::connect(services::ipc::socket_path()).is_ok() {
        eprintln!("bar: already running (use --overlay for a test copy)");
        std::process::exit(1);
    }
    start_services(&hub, primary);

    if let Some(file) = snapshot {
        return snapshot_bar(&hub, &file);
    }
    if let Some(i) = args.iter().position(|a| a == "--snapshot-popup") {
        let (Some(kind), Some(file)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: bar --snapshot-popup <kind> <file.png>");
            std::process::exit(2);
        };
        return snapshot_popup(&hub, kind, file);
    }

    let wl_tx = tx.clone();
    let mut app = Application::new(move |token| {
        let _ = wl_tx.send(LoopEvent::Wayland(token));
    });
    app.run_dispatcher();
    let mut bars: Vec<BarSurface> = Vec::new();
    let mut popup: Option<PopupSurface> = None;
    let mut cheatsheet: Option<CheatsheetSurface> = None;
    // A click outside closed this popup: the same click on its pill must
    // not open it again.
    let mut dismissed: Option<(PopupKind, Instant)> = None;
    // The pointer left a hover popup and its pill: it closes at this time.
    let mut hover_close: Option<Instant> = None;
    // The palette fades over 350 ms when the wallpaper changes.
    let mut palette_fade: Option<(Theme, Theme, Instant)> = None;

    loop {
        let mut wait = match palette_fade {
            Some(_) => Duration::from_millis(16),
            None => until_next_minute(),
        };
        if let Some(at) = hover_close {
            wait = wait.min(at.saturating_duration_since(Instant::now()));
        }
        // Only new data or the clock ask for a frame: a Wayland dispatch with
        // nothing for us (a buffer released after presenting) must not, or
        // every frame would ask for the next one.
        let mut ipc: Option<(Vec<String>, std::sync::mpsc::Sender<String>)> = None;
        let (events, redraw) = match rx.recv_timeout(wait) {
            Ok(LoopEvent::Wayland(token)) => (app.dispatch_pending(token), false),
            Ok(LoopEvent::Ipc(words, reply)) => {
                ipc = Some((words, reply));
                (Vec::new(), false)
            }
            Ok(LoopEvent::Changed) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (Vec::new(), true),
            Ok(_) => (Vec::new(), false),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if app.is_disconnected() {
            if app.is_gpu_lost() {
                restart_after_gpu_loss();
            }
            break;
        }

        if let Some((from, to, start)) = palette_fade {
            let k = start.elapsed().as_secs_f32() / 0.35;
            let theme = if k >= 1.0 {
                palette_fade = None;
                to
            } else {
                from.lerp(&to, ui::ease_in_out_quad(k))
            };
            hub.read().theme = Some(theme);
        }
        if let Some(next) = theme_changed(&hub) {
            let current = hub.read().theme.unwrap_or(next);
            palette_fade = Some((current, next, Instant::now()));
        }

        for e in &events {
            match e {
                WaylandEvent::OutputDestroyed(o) => bars.retain(|b| &b.output != o),
                WaylandEvent::LayerShellClosed(l) => bars.retain(|b| b.surface.get_content() != l),
                _ => {}
            }
        }
        let outputs: Vec<WlOutput> = app.output_state.outputs().collect();
        for output in outputs {
            if bars.iter().any(|b| b.output == output) {
                continue;
            }
            bars.push(open_bar(&app, output, overlay));
        }

        let state = hub.read();
        let redraw = redraw || palette_fade.is_some();
        let open = popup.as_ref().map(|p| (p.output.clone(), p.kind));
        for bar in &mut bars {
            if bar.view.monitor.is_empty() {
                bar.view.monitor = app.output_state.info(&bar.output).and_then(|i| i.name).unwrap_or_default();
            }
            bar.view.open = open.as_ref().filter(|(o, _)| *o == bar.output).map(|(_, k)| *k);
            bar.configured |= events.iter().any(|e| matches!(e, WaylandEvent::LayerShellConfigure(l, _) if l == bar.surface.get_content()));
            let BarSurface { surface, view, configured, .. } = bar;
            surface.handle_events(&mut app, &events, &mut |ui| view.ui(ui, &state));
            if *configured && redraw {
                surface.request_frame();
            }
        }
        if let Some(p) = popup.as_mut() {
            p.configured |= events.iter().any(|e| matches!(e, WaylandEvent::LayerShellConfigure(l, _) if l == p.surface.get_content()));
            for e in &events {
                if let WaylandEvent::PointerEvent((surface, _, kind)) = e
                    && surface == p.surface.wl_surface()
                {
                    match kind {
                        smithay_client_toolkit::seat::pointer::PointerEventKind::Enter { .. } => p.pointer_inside = true,
                        smithay_client_toolkit::seat::pointer::PointerEventKind::Leave { .. } => p.pointer_inside = false,
                        _ => {}
                    }
                }
            }
            let PopupSurface { surface, view, configured, .. } = p;
            surface.handle_events(&mut app, &events, &mut |ui| view.ui(ui, &state));
            if *configured && redraw {
                surface.request_frame();
            }
        }
        if let Some(c) = cheatsheet.as_mut() {
            for e in &events {
                match e {
                    WaylandEvent::LayerShellConfigure(l, _) if l == c.surface.get_content() => c.configured = true,
                    WaylandEvent::LayerShellClosed(l) if l == c.surface.get_content() => c.view.close = true,
                    _ => {}
                }
            }
            let CheatsheetSurface { surface, view, configured } = c;
            surface.handle_events(&mut app, &events, &mut |ui| view.ui(ui, &state));
            if *configured && redraw {
                surface.request_frame();
            }
        }
        drop(state);
        if cheatsheet.as_ref().is_some_and(|c| c.view.close) {
            cheatsheet = None;
        }
        if let Some(p) = popup.as_mut()
            && !p.view.changes.is_empty()
        {
            let changes = std::mem::take(&mut p.view.changes);
            hub.update(|s| {
                for f in changes {
                    f(s);
                }
                true
            });
        }

        // What the bars and the popup asked for.
        let mut want: Option<Option<(usize, PopupKind)>> = None;
        let mut pin = false;
        let grab_cleared = popup.as_ref().is_some_and(|p| {
            p.grab.as_ref().is_some_and(|g| events.iter().any(|e| matches!(e, WaylandEvent::FocusGrabCleared(id) if *id == g.id())))
        });
        if grab_cleared {
            dismissed = popup.as_ref().map(|p| (p.kind, Instant::now()));
            want = Some(None);
        }
        if popup.as_ref().is_some_and(|p| p.view.close) {
            want = Some(None);
        }
        // Its monitor went away (or the compositor closed it): gone too, not
        // kept drawing into a closed surface.
        let popup_lost = popup.as_ref().is_some_and(|p| {
            events.iter().any(|e| match e {
                WaylandEvent::LayerShellClosed(l) => l == p.surface.get_content(),
                WaylandEvent::OutputDestroyed(o) => *o == p.output,
                _ => false,
            })
        });
        if popup_lost {
            want = Some(None);
        }
        for (i, bar) in bars.iter_mut().enumerate() {
            for request in std::mem::take(&mut bar.view.requests) {
                let kind = match request {
                    widgets::Request::Toggle(kind) => kind,
                    widgets::Request::TrayMenu(item) => {
                        let shown = hub.read().tray_menu.as_ref().map(|m| m.item.clone());
                        let is_open = popup.as_ref().is_some_and(|p| p.kind == PopupKind::TrayMenu && p.output == bar.output);
                        if is_open && shown.as_deref() == Some(item.as_str()) {
                            want = Some(None);
                            continue;
                        }
                        let found = hub.read().tray.items.iter().find(|i| i.id == item).cloned();
                        if let Some(found) = found {
                            hub.update(|s| {
                                s.tray_menu_failed = false;
                                s.tray_menu.take().is_some()
                            });
                            services::dbusmenu::open(hub.clone(), &found);
                            want = Some(Some((i, PopupKind::TrayMenu)));
                        }
                        continue;
                    }
                };
                let is_open = popup.as_ref().is_some_and(|p| p.kind == kind && p.output == bar.output);
                let just_dismissed = dismissed.is_some_and(|(k, at)| k == kind && at.elapsed() < Duration::from_millis(300));
                want = Some(if is_open || just_dismissed { None } else { Some((i, kind)) });
            }
        }
        // `bar ipc <popup> toggle|open|close`, on the focused monitor.
        if let Some((words, reply)) = ipc.take_if(|(w, _)| w.first().map(String::as_str) == Some("cheatsheet")) {
            let answer = match words.get(1).map(String::as_str) {
                Some("toggle") if cheatsheet.is_some() => {
                    cheatsheet = None;
                    "ok".to_owned()
                }
                Some("toggle") => {
                    services::cheatsheet::load(hub.clone());
                    let focused = hub.read().hypr.focused_monitor.clone();
                    let output = bars.iter().find(|b| b.view.monitor == focused).or(bars.first()).map(|b| b.output.clone());
                    cheatsheet = output.map(|o| open_cheatsheet(&app, &o));
                    "ok".to_owned()
                }
                _ => format!("unknown command: {}", words.join(" ")),
            };
            let _ = reply.send(answer);
        }
        if let Some((words, reply)) = ipc {
            let answer = match (words.first().and_then(|w| widgets::popup::kind_from_name(w)), words.get(1).map(String::as_str)) {
                // As in Quickshell: the notes app's own window, not the popup.
                (Some(PopupKind::Notes), Some("toggle")) => {
                    services::notes::run(&["toggle"]);
                    "ok".to_owned()
                }
                (Some(PopupKind::Notes), Some("newNote")) => {
                    services::notes::run(&["new"]);
                    "ok".to_owned()
                }
                (Some(PopupKind::Screenshot), Some("gif")) => {
                    services::gif::toggle_region();
                    "ok".to_owned()
                }
                (Some(kind), Some(f @ ("toggle" | "open" | "close"))) => {
                    let focused = hub.read().hypr.focused_monitor.clone();
                    let bar = bars.iter().position(|b| b.view.monitor == focused).or(if bars.is_empty() { None } else { Some(0) });
                    let is_open = popup.as_ref().is_some_and(|p| p.kind == kind);
                    match (bar, f, is_open) {
                        (_, "close", _) | (_, "toggle", true) => {
                            if is_open {
                                want = Some(None);
                            }
                            "ok".to_owned()
                        }
                        (_, "open", true) => "ok".to_owned(),
                        (Some(i), _, false) if bars[i].view.anchors.contains_key(&kind) => {
                            want = Some(Some((i, kind)));
                            pin = true;
                            "ok".to_owned()
                        }
                        _ => format!("{} is not on the bar", words[0]),
                    }
                }
                _ => format!("unknown command: {}", words.join(" ")),
            };
            let _ = reply.send(answer);
        }

        // Hover popups: open while the pointer is on the pill or the popup.
        let click_popup_open = popup.as_ref().is_some_and(|p| p.pinned);
        if want.is_none() && !click_popup_open {
            let hovered = bars.iter().enumerate().find_map(|(i, b)| b.view.hovering.filter(|k| widgets::popup::is_hover(*k)).map(|k| (i, k)));
            let current = popup.as_ref().map(|p| (bars.iter().position(|b| b.output == p.output), p.kind, p.pointer_inside));
            match (hovered, current) {
                (Some((i, k)), Some((Some(j), kind, _))) if i == j && k == kind => hover_close = None,
                (Some(h), _) => {
                    want = Some(Some(h));
                    hover_close = None;
                }
                (None, Some((_, _, true))) => hover_close = None,
                (None, Some(_)) => match hover_close {
                    Some(at) if Instant::now() >= at => {
                        want = Some(None);
                        hover_close = None;
                    }
                    Some(_) => {}
                    None => hover_close = Some(Instant::now() + Duration::from_millis(150)),
                },
                (None, None) => hover_close = None,
            }
        }

        if let Some(next) = want {
            if let Some(old) = popup.take() {
                hub.update(|s| {
                    if old.kind == PopupKind::Wallpaper {
                        services::wallpapers::send(services::wallpapers::Cmd::ClearError);
                    }
                    if old.kind == PopupKind::Power {
                        s.power.close = false;
                        if !s.power.pending {
                            s.power.action.clear();
                            s.power.error.clear();
                        }
                    }
                    s.open_popups.remove(&old.kind)
                });
            }
            if let Some((i, kind)) = next
                && let Some(bar) = bars.get(i)
            {
                popup = open_popup(&app, bar, kind, &hub, pin || !widgets::popup::is_hover(kind));
                if popup.is_some() {
                    hub.update(|s| s.open_popups.insert(kind));
                    popup_opened(&hub, kind);
                }
            }
            hub.redraw();
        }

        // The popup follows the size of what it draws.
        if let Some(p) = popup.as_mut() {
            let h = (p.view.content_height.ceil() as u32).clamp(1, p.view.max_height as u32);
            let w = p.view.want_width.map_or(p.width, |w| w.ceil() as u32);
            if p.configured && (h != p.height || w != p.width) && p.view.content_height > 0.0 {
                p.height = h;
                p.width = w;
                // The new size goes with a frame drawn at it (one commit):
                // alone, the compositor shows the old frame in the new box.
                let state = hub.read();
                let PopupSurface { surface, view, .. } = p;
                surface.resize(&mut app, w, h, &mut |ui| view.ui(ui, &state));
            }
        }
    }
}

/// The GPU was lost (driver reset) but Hyprland runs: this process can't
/// draw again, a new one can. It replaces this one, same arguments; if the
/// GPU is still gone, the new one fails to start instead of looping.
fn restart_after_gpu_loss() {
    use std::os::unix::process::CommandExt;
    log::error!("GPU lost: starting the bar again");
    std::thread::sleep(Duration::from_secs(2));
    // The name it was started with (found in PATH again): current_exe()
    // would be the deleted file after a reinstall.
    let mut args = std::env::args_os();
    let Some(exe) = args.next() else { return };
    // Only returns if exec failed.
    let e = std::process::Command::new(exe).args(args).exec();
    log::error!("could not restart: {e}");
}

fn open_cheatsheet(app: &Application, output: &WlOutput) -> CheatsheetSurface {
    let layer = app.layer_shell.create_layer_surface(
        &app.qh,
        app.compositor_state.create_surface(&app.qh),
        Layer::Overlay,
        Some("bar-cheatsheet"),
        Some(output),
    );
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    layer.set_size(0, 0);
    layer.commit();
    let (w, h) = app.output_state.info(output).and_then(|i| i.logical_size).map(|(w, h)| (w as u32, h as u32)).unwrap_or((1920, 1080));
    CheatsheetSurface { surface: EguiSurfaceState::new(app, layer, w, h), view: widgets::cheatsheet::CheatsheetView::new(), configured: false }
}

/// Wakes what a popup shows that is only fetched while it is open.
fn popup_opened(hub: &Hub, kind: PopupKind) {
    match kind {
        PopupKind::Network => services::network::refresh(),
        PopupKind::SysStats => services::sysstats::refresh(),
        PopupKind::Weather => services::weather::wake(),
        PopupKind::Media => services::media::wake(),
        PopupKind::Notifications => services::notifications::opened(hub),
        PopupKind::Wallpaper => services::wallpapers::send(services::wallpapers::Cmd::Refresh),
        PopupKind::Clipboard => services::clipboard::send(services::clipboard::Cmd::Refresh),
        PopupKind::Notes => services::notes::refresh(),
        PopupKind::Updates => services::updates::wake(),
        _ => {}
    }
}

/// A popup under its pill on `bar`: left-aligned with the pill on the left
/// half of the bar, right-aligned on the right half.
fn open_popup(app: &Application, bar: &BarSurface, kind: PopupKind, hub: &Hub, pinned: bool) -> Option<PopupSurface> {
    let pill = *bar.view.anchors.get(&kind)?;
    let mut width = widgets::popup::width(kind).round() as u32;
    let (output_width, output_height) =
        app.output_state.info(&bar.output).and_then(|i| i.logical_size).map(|(w, h)| (w as f32, h as f32)).unwrap_or((1920.0, 1080.0));
    let layer = app.layer_shell.create_layer_surface(
        &app.qh,
        app.compositor_state.create_surface(&app.qh),
        Layer::Overlay,
        Some("bar-popup"),
        Some(&bar.output),
    );
    // Under the pill: the bar's top margin plus the pill's bottom.
    let top = 6 + pill.bottom().round() as i32;
    if pill.center().x < output_width / 2.0 {
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(top, 0, 0, pill.left().round() as i32);
    } else {
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_margin(top, (output_width - pill.right()).round() as i32, 0, 0);
    }
    // Room down to the screen's bottom edge, less a gap.
    let max_height = (output_height as i32 - top - 8).max(100) as u32;
    // Placed from the screen's edge, not below the bars' reserved space.
    layer.set_exclusive_zone(-1);
    // Click popups take the keyboard (Escape closes them; some have text
    // fields); the focus grab gives it to them.
    layer.set_keyboard_interactivity(if pinned {
        KeyboardInteractivity::OnDemand
    } else {
        KeyboardInteractivity::None
    });
    // Sized to what it draws before it is shown: resizing it after would
    // be animated by Hyprland, a smear for a moment.
    let mut view = widgets::popup::PopupView::new(kind, bar.view.monitor.clone());
    view.max_height = max_height as f32;
    let mut surface = EguiSurfaceState::new(app, layer, width, max_height);
    {
        let state = hub.read();
        surface.measure(width, max_height, &mut |ui| view.ui(ui, &state));
    }
    if let Some(w) = view.want_width {
        width = w.ceil() as u32;
    }
    let height = (view.content_height.ceil() as u32).clamp(1, max_height);
    let layer = surface.get_content();
    layer.set_size(width, height);
    layer.commit();
    let grab = if pinned { app.focus_grab(&[layer.wl_surface()]) } else { None };
    Some(PopupSurface {
        kind,
        output: bar.output.clone(),
        surface,
        view,
        grab,
        width,
        height,
        configured: false,
        pointer_inside: false,
        pinned,
    })
}

/// The theme to fade to, if the palette file changed.
fn theme_changed(hub: &Hub) -> Option<Theme> {
    let mut s = hub.read();
    if !std::mem::take(&mut s.palette_changed) {
        return None;
    }
    drop(s);
    Some(Theme::load())
}

fn start_services(hub: &Arc<Hub>, primary: bool) {
    hub.read().theme = Some(Theme::load());
    let palette_hub = hub.clone();
    state::spawn("palette", move || {
        services::watch_file(&theme::palette_file(), || {
            palette_hub.update(|s| {
                s.palette_changed = true;
                true
            })
        })
    });
    services::hyprland::spawn(hub.clone());
    services::sysstats::spawn(hub.clone());
    services::network::spawn(hub.clone());
    services::bluetooth::spawn(hub.clone());
    services::weather::spawn(hub.clone());
    services::mouse::spawn(hub.clone());
    services::notifications::spawn(hub.clone());
    services::nightlight::spawn(hub.clone());
    services::power::spawn(hub.clone());
    services::gif::init(hub.clone());
    services::wallpapers::spawn(hub.clone());
    services::clipboard::spawn(hub.clone());
    services::notes::spawn(hub.clone());
    services::reminders::spawn(hub.clone(), primary);
    services::ipc::spawn(hub.clone());
    services::audio::spawn(hub.clone());
    services::media::spawn(hub.clone());
    services::tray::spawn(hub.clone());
    services::updates::spawn(hub.clone());
}

fn open_bar(app: &Application, output: WlOutput, overlay: bool) -> BarSurface {
    let name = app.output_state.info(&output).and_then(|i| i.name).unwrap_or_default();
    let layer = app.layer_shell.create_layer_surface(
        &app.qh,
        app.compositor_state.create_surface(&app.qh),
        Layer::Top,
        Some("bar"),
        Some(&output),
    );
    layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
    layer.set_size(0, theme::BAR_HEIGHT);
    // Not anchored at the bottom, but it still counts: the reserved zone is
    // 34 + 6 - 3 = 37 px, so windows start 3 px into the strip under the pills.
    layer.set_margin(6, 0, -3, 0);
    layer.set_exclusive_zone(if overlay { 0 } else { theme::BAR_HEIGHT as i32 + 6 - 3 });
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.commit();
    BarSurface {
        output,
        surface: EguiSurfaceState::new(app, layer, 1920, theme::BAR_HEIGHT),
        view: widgets::BarView::new(name),
        configured: false,
    }
}

/// Draws a popup off screen to a PNG, as if it were open.
fn snapshot_popup(hub: &Arc<Hub>, kind: &str, file: &str) {
    let Some(kind) = widgets::popup::kind_from_name(kind) else {
        eprintln!("bar: unknown popup {kind}");
        std::process::exit(2);
    };
    hub.update(|s| s.open_popups.insert(kind));
    popup_opened(hub, kind);
    std::thread::sleep(Duration::from_secs(3));
    if kind == PopupKind::TrayMenu {
        // The menu of the first tray item that has one (BAR_TRAY_ITEM picks
        // another by a part of its id).
        let pick = std::env::var("BAR_TRAY_ITEM").unwrap_or_default();
        let item = hub.read().tray.items.iter().find(|i| i.menu.is_some() && i.id.contains(&pick)).cloned();
        if let Some(item) = item {
            services::dbusmenu::open(hub.clone(), &item);
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    let mut view = widgets::popup::PopupView::new(kind, "DP-3".into());
    let width = widgets::popup::width(kind).round() as u32;
    // Twice: the first pass measures the height.
    let state = hub.read();
    let _ = egui_wayland::snapshot::save(std::path::Path::new(file), width, 900, false, |ui| view.ui(ui, &state));
    let height = view.content_height.ceil().max(1.0) as u32;
    let width = view.want_width.map_or(width, |w| w.ceil() as u32);
    // A new view: each snapshot has an egui context of its own.
    let mut view = widgets::popup::PopupView::new(kind, "DP-3".into());
    if let Err(e) = egui_wayland::snapshot::save(std::path::Path::new(file), width, height, false, |ui| view.ui(ui, &state)) {
        eprintln!("bar: {e}");
        std::process::exit(1);
    }
}

/// Draws one bar off screen to a PNG (after the services had a moment).
fn snapshot_bar(hub: &Arc<Hub>, file: &str) {
    std::thread::sleep(Duration::from_secs(3));
    let monitor = std::env::var("BAR_MONITOR").unwrap_or_else(|_| "DP-3".into());
    let mut view = widgets::BarView::new(monitor);
    let state = hub.read();
    if let Err(e) = egui_wayland::snapshot::save(std::path::Path::new(file), 1920, theme::BAR_HEIGHT, false, |ui| view.ui(ui, &state)) {
        eprintln!("bar: {e}");
        std::process::exit(1);
    }
}
