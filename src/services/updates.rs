//! Updates of the apps in ~/.local/bin from their GitHub releases
//! (release-updater): the bar itself, launcher, notifctl, stickynotes and
//! diskmap. Checked a minute after start, every 6 hours and when the
//! updates popup opens (if the last check is 10 minutes old); installed
//! only when asked (`install`), then what runs is restarted: notifications
//! through systemd, stickynotes through its own quit, the bar last, in
//! place. The launcher and diskmap take the new file the next time they
//! start.

use crate::state::Hub;
use release_updater::Release;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;
use std::time::Instant;

const FIRST_CHECK: Duration = Duration::from_secs(60);
const RECHECK: Duration = Duration::from_secs(6 * 3600);
/// Opening the popup checks again only if the last check is this old.
const STALE: Duration = Duration::from_secs(600);

struct App {
    /// Shown in the popup.
    name: &'static str,
    /// The file in ~/.local/bin, and the release file's prefix.
    binary: &'static str,
    repo: &'static str,
}

const APPS: [App; 5] = [
    App { name: "Bar", binary: "bar", repo: "ThEeLxD192/bar" },
    App { name: "Launcher", binary: "launcher", repo: "ThEeLxD192/launcher" },
    App { name: "Notifications", binary: "notifctl", repo: "ThEeLxD192/notifications" },
    App { name: "Sticky notes", binary: "stickynotes", repo: "ThEeLxD192/stickynotes" },
    App { name: "Disk usage", binary: "diskmap", repo: "ThEeLxD192/diskmap" },
];

/// An app with a newer release than the file installed.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub name: &'static str,
    pub binary: &'static str,
    /// What `<binary> --version` says; None for a build without it.
    pub installed: Option<String>,
    pub release: Release,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    /// Downloading and putting in place this app ("Launcher").
    Installing(&'static str),
    /// Installed; the bar starts again.
    Restarting,
    /// An install failed: why.
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Updates {
    pub pending: Vec<Pending>,
    pub phase: Phase,
    /// When the last check ended ("14:05").
    pub checked: Option<String>,
    /// Why the last check could not ask GitHub (offline, rate limit).
    pub error: Option<String>,
}

enum Cmd {
    /// Check now.
    Check,
    /// Check unless the last check is recent (the popup opened).
    Wake,
    Install,
}

static CMD: OnceLock<Sender<Cmd>> = OnceLock::new();

fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(cmd);
    }
}

/// The popup opened.
pub fn wake() {
    send(Cmd::Wake);
}

pub fn check() {
    send(Cmd::Check);
}

/// Installs every pending update, then restarts what runs.
pub fn install() {
    send(Cmd::Install);
}

fn bin_dir() -> PathBuf {
    PathBuf::from(super::home()).join(".local/bin")
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = CMD.set(tx);
    crate::state::spawn("updates", move || {
        let mut next = Instant::now() + FIRST_CHECK;
        let mut last: Option<Instant> = None;
        loop {
            let cmd = match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(cmd) => Some(cmd),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            };
            match cmd {
                Some(Cmd::Install) => install_all(&hub),
                Some(Cmd::Wake) if last.is_some_and(|t| t.elapsed() < STALE) => continue,
                None | Some(Cmd::Check | Cmd::Wake) => {}
            }
            run_check(&hub);
            last = Some(Instant::now());
            next = Instant::now() + RECHECK;
        }
    });
}

fn run_check(hub: &Hub) {
    let busy = hub.update_with(|s| {
        let busy = matches!(s.updates.phase, Phase::Installing(_) | Phase::Restarting);
        // A failed install keeps its message until the next try.
        if !busy && !matches!(s.updates.phase, Phase::Failed(_)) {
            s.updates.phase = Phase::Checking;
        }
        busy
    });
    if busy {
        return;
    }
    let mut pending = Vec::new();
    let mut error = None;
    for app in &APPS {
        let path = bin_dir().join(app.binary);
        // Only what is installed there.
        if !path.is_file() {
            continue;
        }
        let installed = installed_version(&path, app.binary);
        match release_updater::latest(app.repo, &release_updater::asset_name(app.binary)) {
            Ok(Some(release)) => {
                let newer = installed.as_deref().is_none_or(|v| release_updater::is_newer(&release.version, v));
                if newer {
                    pending.push(Pending { name: app.name, binary: app.binary, installed, release });
                }
            }
            Ok(None) => {}
            Err(e) => {
                log::info!("updates: {}: {e}", app.repo);
                error = Some(e);
            }
        }
    }
    let checked = chrono::Local::now().format("%H:%M").to_string();
    hub.update(|s| {
        if s.updates.phase == Phase::Checking {
            s.updates.phase = Phase::Idle;
        }
        s.updates.pending = pending;
        s.updates.checked = Some(checked);
        s.updates.error = error;
        true
    });
}

/// "<binary> X.Y.Z" from `<path> --version`, or None (a build from before
/// --version). Run with no display, so an old build that takes the flag
/// for something else cannot open a window, and stopped after 3 s.
fn installed_version(path: &Path, binary: &str) -> Option<String> {
    let mut child = Command::new(path)
        .arg("--version")
        .env("WAYLAND_DISPLAY", "no-display")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .env("DISKMAP_NO_UPDATE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    parse_version_line(&out, binary)
}

fn parse_version_line(out: &str, binary: &str) -> Option<String> {
    let mut words = out.lines().next()?.split_whitespace();
    let (name, version) = (words.next()?, words.next()?);
    (name == binary && release_updater::parse_version(version).is_some()).then(|| version.to_owned())
}

fn install_all(hub: &Hub) {
    let pending = hub.read().updates.pending.clone();
    let mut done = Vec::new();
    for p in &pending {
        hub.set(|s| &mut s.updates.phase, Phase::Installing(p.name));
        if let Err(e) = release_updater::install_to(&p.release, &bin_dir().join(p.binary)) {
            log::warn!("updates: {}: {e}", p.binary);
            hub.set(|s| &mut s.updates.phase, Phase::Failed(format!("{}: {e}", p.name)));
            restart(hub, &done);
            return;
        }
        done.push(p.binary);
    }
    hub.set(|s| &mut s.updates.phase, Phase::Idle);
    restart(hub, &done);
}

/// Starts again what runs of the apps just installed; the bar last.
fn restart(hub: &Hub, done: &[&str]) {
    if done.contains(&"notifctl") {
        // Only if it runs: try-restart leaves a stopped service alone.
        let _ = Command::new("systemctl").args(["--user", "try-restart", "notifications.service"]).status();
    }
    if done.contains(&"stickynotes") && running("stickynotes") {
        let path = bin_dir().join("stickynotes");
        let _ = Command::new(&path).arg("quit").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let deadline = Instant::now() + Duration::from_secs(5);
        while running("stickynotes") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        // As Hyprland starts it (hyprland.lua), or directly without uwsm.
        let started = Command::new("uwsm").args(["app", "--", "stickynotes", "desktop"]).stdin(Stdio::null()).stdout(Stdio::null()).spawn();
        match started {
            Ok(mut child) => crate::state::spawn("reap", move || {
                let _ = child.wait();
            }),
            Err(_) => super::exec_detached(&[&path.to_string_lossy(), "desktop"]),
        }
    }
    if done.contains(&"bar") {
        hub.set(|s| &mut s.updates.phase, Phase::Restarting);
        // A moment to show it.
        std::thread::sleep(Duration::from_millis(500));
        restart_bar();
    }
}

fn running(name: &str) -> bool {
    Command::new("pgrep").args(["-x", name]).stdout(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// The bar in place of this process (the same PID, so systemd keeps
/// following it), with the name it was started with: current_exe() would
/// be the replaced file.
fn restart_bar() {
    use std::os::unix::process::CommandExt;
    let mut args = std::env::args_os();
    let Some(exe) = args.next() else { return };
    let e = Command::new(exe).args(args).exec();
    log::error!("updates: could not restart the bar: {e}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_lines() {
        assert_eq!(parse_version_line("launcher 0.1.2\n", "launcher").as_deref(), Some("0.1.2"));
        assert_eq!(parse_version_line("notifctl 1.0.0", "notifctl").as_deref(), Some("1.0.0"));
        // Builds from before --version.
        assert_eq!(parse_version_line("launcher: invalid arguments", "launcher"), None);
        assert_eq!(parse_version_line("", "bar"), None);
        assert_eq!(parse_version_line("stickynotes 0.1.2", "launcher"), None);
    }
}
