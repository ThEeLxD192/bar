//! CPU, RAM and GPU load, read from /proc and sysfs every 4 s (the pill).
//! Temperatures, disks and battery only while a sysstats popup is open.

use crate::state::Hub;
use crate::state::PopupKind;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default, Clone, PartialEq)]
pub struct Stats {
    pub cpu: Option<u32>,
    pub ram: Option<u32>,
    /// Used RAM as `free -h` shows it ("12.3Gi").
    pub ram_used: Option<String>,
    pub gpu: Option<u32>,
    pub cpu_temp: Option<i32>,
    pub gpu_temp: Option<i32>,
    pub disks: Vec<Disk>,
    pub battery: Option<(u32, String)>,
}

#[derive(Clone, PartialEq)]
pub struct Disk {
    pub mount: String,
    pub used: String,
    pub total: String,
    pub percent: u32,
}

/// (total, idle + iowait) jiffies.
fn cpu_times() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let v: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
    (v.len() == 8).then(|| (v.iter().sum(), v[3] + v[4]))
}

/// `free -h` (procps-ng): 1024-based with an "i", one decimal while it fits
/// in 5 characters.
pub fn format_kib(kib: u64) -> String {
    let bytes = kib * 1024;
    if bytes < 1000 {
        return format!("{bytes}B");
    }
    for (i, unit) in ["K", "M", "G", "T", "P"].iter().enumerate() {
        let value = bytes as f64 / 1024f64.powi(i as i32 + 1);
        let with_decimal = format!("{value:.1}{unit}i");
        if with_decimal.len() <= 5 {
            return with_decimal;
        }
        let whole = format!("{}{unit}i", value.trunc());
        if whole.len() <= 5 {
            return whole;
        }
    }
    format!("{}Pi", bytes / 1024u64.pow(5))
}

fn ram() -> Option<(u32, String)> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let field = |name: &str| -> Option<u64> { info.lines().find(|l| l.starts_with(name))?.split_whitespace().nth(1)?.parse().ok() };
    let (total, avail) = (field("MemTotal:")?, field("MemAvailable:")?);
    let used = total.checked_sub(avail)?;
    Some(((used * 100 / total.max(1)) as u32, format_kib(used)))
}

/// The card that boots the display (boot_vga), else the first one.
fn gpu_card() -> Option<PathBuf> {
    let mut cards: Vec<PathBuf> = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            n.starts_with("card") && !n.contains('-') && p.join("device").is_dir()
        })
        .collect();
    cards.sort();
    let boot = cards.iter().find(|c| std::fs::read_to_string(c.join("device/boot_vga")).is_ok_and(|v| v.trim() == "1"));
    boot.or(cards.first()).cloned()
}

fn read_i64(path: impl AsRef<std::path::Path>) -> Option<i64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn hwmons() -> Vec<PathBuf> {
    std::fs::read_dir("/sys/class/hwmon").map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Tctl/Tdie (AMD) or Package (Intel), else a thermal zone that is the CPU.
fn cpu_temp() -> Option<i32> {
    for hw in hwmons() {
        let name = std::fs::read_to_string(hw.join("name")).unwrap_or_default();
        if !matches!(name.trim(), "k10temp" | "zenpower" | "coretemp" | "cpu_thermal") {
            continue;
        }
        for i in 1..10 {
            let label = std::fs::read_to_string(hw.join(format!("temp{i}_label"))).unwrap_or_default();
            if label.is_empty() || matches!(label.trim(), "Tctl" | "Tdie" | "Package id 0" | "CPU") {
                if let Some(v) = read_i64(hw.join(format!("temp{i}_input"))) {
                    return Some((v / 1000) as i32);
                }
            }
        }
    }
    for zone in std::fs::read_dir("/sys/class/thermal").ok()?.flatten().map(|e| e.path()) {
        let kind = std::fs::read_to_string(zone.join("type")).unwrap_or_default().to_lowercase();
        if ["cpu", "processor", "package", "x86_pkg"].iter().any(|k| kind.contains(k)) {
            if let Some(v) = read_i64(zone.join("temp")) {
                return Some((v / 1000) as i32);
            }
        }
    }
    None
}

fn gpu_temp(card: &PathBuf) -> Option<i32> {
    for hw in std::fs::read_dir(card.join("device/hwmon")).ok()?.flatten().map(|e| e.path()) {
        for i in 1..10 {
            let label = std::fs::read_to_string(hw.join(format!("temp{i}_label"))).unwrap_or_default().to_lowercase();
            let label = label.trim();
            if label == "edge" || label == "junction" || label == "gpu" || label.starts_with("gpu ") {
                if let Some(v) = read_i64(hw.join(format!("temp{i}_input"))) {
                    return Some((v / 1000) as i32);
                }
            }
        }
    }
    None
}

/// `df -h` sizes: 1024-based, one decimal below 10.
fn human(bytes: u64) -> String {
    let units = ["B", "K", "M", "G", "T", "P"];
    let mut value = bytes as f64;
    let mut i = 0;
    while value >= 1024.0 && i < units.len() - 1 {
        value /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes}")
    } else if value < 10.0 {
        format!("{:.1}{}", (value * 10.0).ceil() / 10.0, units[i])
    } else {
        format!("{}{}", value.ceil(), units[i])
    }
}

/// /proc/mounts escapes spaces and such as \040.
fn unescape_mount(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() {
            if let Some(code) = std::str::from_utf8(&b[i + 1..i + 4]).ok().and_then(|d| u8::from_str_radix(d, 8).ok()) {
                out.push(code);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Local filesystems, one per source device (`df -hPTl` filtered as
/// sysstats.sh did).
fn disks() -> Vec<Disk> {
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in mounts.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        if f.len() < 3 {
            continue;
        }
        let (source, mount, fs) = (f[0], unescape_mount(f[1]), f[2]);
        if !matches!(fs, "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "f2fs" | "ntfs" | "ntfs3" | "exfat" | "zfs" | "fuseblk") {
            continue;
        }
        if !seen.insert(source.to_owned()) {
            continue;
        }
        let Ok(st) = rustix::fs::statvfs(mount.as_str()) else { continue };
        let block = st.f_frsize;
        let total = st.f_blocks * block;
        let used = (st.f_blocks - st.f_bfree) * block;
        let avail = st.f_bavail * block;
        // df: used / (used + available), rounded up.
        let percent = if used + avail > 0 { ((used * 100) as f64 / (used + avail) as f64).ceil() as u32 } else { 0 };
        out.push(Disk { mount, used: human(used), total: human(total), percent });
    }
    out
}

fn battery() -> Option<(u32, String)> {
    for p in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()) {
        if !p.file_name()?.to_str()?.starts_with("BAT") {
            continue;
        }
        let capacity = read_i64(p.join("capacity"))?;
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default().trim().to_owned();
        return Some((capacity as u32, if status.is_empty() { "N/A".into() } else { status }));
    }
    None
}

static REFRESH: std::sync::OnceLock<std::sync::mpsc::Sender<()>> = std::sync::OnceLock::new();

/// Reads again now (the pill's click; opening the popup).
pub fn refresh() {
    if let Some(tx) = REFRESH.get() {
        let _ = tx.send(());
    }
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = REFRESH.set(tx);
    crate::state::spawn("sysstats", move || {
        let card = gpu_card();
        let busy_path = card.as_ref().map(|c| c.join("device/gpu_busy_percent")).filter(|p| p.exists());
        let mut last = cpu_times();
        loop {
            let now = cpu_times();
            let cpu = match (last, now) {
                (Some((t0, i0)), Some((t1, i1))) if t1 > t0 => {
                    Some(((100 * (t1 - t0).saturating_sub(i1.saturating_sub(i0))) / (t1 - t0)).min(100) as u32)
                }
                _ => None,
            };
            last = now;
            let gpu = busy_path.as_ref().and_then(read_i64).map(|v| v as u32);
            let ram = ram();
            let details = hub.is_open(PopupKind::SysStats);
            let (cpu_temp, gpu_temp, disks, battery) = if details {
                (cpu_temp(), card.as_ref().and_then(gpu_temp), disks(), battery())
            } else {
                let s = hub.read();
                (s.stats.cpu_temp, s.stats.gpu_temp, s.stats.disks.clone(), s.stats.battery.clone())
            };
            let stats = Stats {
                // The first sample has nothing to compare with: keep the last.
                cpu: cpu.or(hub.read().stats.cpu),
                ram: ram.as_ref().map(|r| r.0),
                ram_used: ram.map(|r| r.1),
                gpu,
                cpu_temp,
                gpu_temp,
                disks,
                battery,
            };
            hub.set(|s| &mut s.stats, stats);
            let _ = rx.recv_timeout(Duration::from_secs(4));
        }
    });
}
