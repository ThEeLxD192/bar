//! Services: each follows one source on threads of its own and writes what
//! the bars show into the shared state (`crate::state::Hub`).

pub mod audio;
pub mod bluetooth;
pub mod cheatsheet;
pub mod clipboard;
pub mod dbusmenu;
pub mod gif;
pub mod hyprland;
pub mod ipc;
pub mod media;
pub mod mouse;
pub mod network;
pub mod nightlight;
pub mod notes;
pub mod power;
pub mod reminders;
pub mod notifications;
pub mod sysstats;
pub mod tray;
pub mod wallpapers;
pub mod weather;

use std::sync::OnceLock;

/// The session bus, shared by every service that needs it.
pub fn session() -> Option<&'static zbus::blocking::Connection> {
    static BUS: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
    BUS.get_or_init(|| zbus::blocking::Connection::session().map_err(|e| log::warn!("session bus: {e}")).ok())
        .as_ref()
}

/// The system bus (NetworkManager, BlueZ, UPower).
pub fn system() -> Option<&'static zbus::blocking::Connection> {
    static BUS: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
    BUS.get_or_init(|| zbus::blocking::Connection::system().map_err(|e| log::warn!("system bus: {e}")).ok())
        .as_ref()
}

/// A property of a D-Bus object, or None.
pub fn prop<T>(conn: &zbus::blocking::Connection, dest: &str, path: &str, iface: &str, name: &str) -> Option<T>
where
    T: TryFrom<zbus::zvariant::OwnedValue>,
    T::Error: Into<zbus::Error>,
{
    let proxy = zbus::blocking::Proxy::new(conn, dest.to_owned(), path.to_owned(), iface.to_owned()).ok()?;
    proxy.get_property(name).ok()
}

/// Runs a program without waiting for it (like Quickshell.execDetached).
pub fn exec_detached(args: &[&str]) {
    let Some((program, rest)) = args.split_first() else { return };
    match std::process::Command::new(program)
        .args(rest)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()
    {
        // Reaped on a thread so it does not stay a zombie.
        Ok(mut child) => crate::state::spawn("reap", move || {
            let _ = child.wait();
        }),
        Err(e) => log::warn!("{program}: {e}"),
    }
}

pub fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

pub fn state_home() -> std::path::PathBuf {
    std::env::var("XDG_STATE_HOME").map(Into::into).unwrap_or_else(|_| format!("{}/.local/state", home()).into())
}

/// Calls `changed` whenever `file` is written or replaced (inotify on its
/// folder, so a file renamed into place counts). Runs forever; returns only
/// if inotify is not available.
/// One of the bar's helper scripts (wallpaper, GIF, OCR, night light), in
/// ~/.config/bar/scripts; Hyprland and systemd call some of them too.
pub fn script(name: &str) -> String {
    format!("{}/.config/bar/scripts/{name}", home())
}

pub fn watch_file(file: &std::path::Path, mut changed: impl FnMut()) {
    use rustix::fs::inotify;
    let Some(dir) = file.parent() else { return };
    let Some(name) = file.file_name().map(|n| n.to_owned()) else { return };
    let _ = std::fs::create_dir_all(dir);
    let Ok(fd) = inotify::init(inotify::CreateFlags::CLOEXEC) else { return };
    let mask = inotify::WatchFlags::CLOSE_WRITE | inotify::WatchFlags::MOVED_TO | inotify::WatchFlags::CREATE | inotify::WatchFlags::DELETE;
    if inotify::add_watch(&fd, dir, mask).is_err() {
        return;
    }
    let mut buf = [std::mem::MaybeUninit::<u8>::uninit(); 4096];
    loop {
        let mut reader = inotify::Reader::new(&fd, &mut buf);
        let mut hit = false;
        loop {
            match reader.next() {
                Ok(event) => {
                    if event.file_name().is_some_and(|n| n.to_bytes() == name.as_encoded_bytes()) {
                        hit = true;
                    }
                }
                Err(rustix::io::Errno::WOULDBLOCK) => break,
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => break,
            }
            // One read's worth of events; the next read blocks.
            if !reader.is_buffer_empty() {
                continue;
            }
            break;
        }
        if hit {
            changed();
        }
    }
}

/// An HTTP client (TLS from the system's OpenSSL), with timeouts.
pub fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(5)))
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .into()
}
