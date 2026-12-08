//! Network state from NetworkManager over D-Bus (no nmcli): the primary
//! connection's kind, name, address and, for Wi-Fi, the signal. Followed
//! through NetworkManager's PropertiesChanged signals; transfer rates are
//! sampled from /proc/net/dev once a second only while a popup shows them.

use super::prop;
use crate::state::Hub;
use crate::state::PopupKind;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum NetType {
    Wifi,
    Eth,
    Vpn,
    Other,
    #[default]
    Disconnected,
}

#[derive(Default, Clone, PartialEq)]
pub struct Net {
    pub kind: NetType,
    /// Wi-Fi signal, 0-100.
    pub signal: u8,
    pub name: String,
    pub ip: String,
    pub device: String,
    pub download: Option<String>,
    pub upload: Option<String>,
}

const NM: &str = "org.freedesktop.NetworkManager";

fn read(conn: &zbus::blocking::Connection) -> Net {
    let mut net = Net::default();
    let Some(primary) = prop::<OwnedObjectPath>(conn, NM, "/org/freedesktop/NetworkManager", NM, "PrimaryConnection") else {
        return net;
    };
    if primary.as_str() == "/" {
        return net;
    }
    let active = "org.freedesktop.NetworkManager.Connection.Active";
    let kind: String = prop(conn, NM, primary.as_str(), active, "Type").unwrap_or_default();
    net.name = prop(conn, NM, primary.as_str(), active, "Id").unwrap_or_default();
    let devices: Vec<OwnedObjectPath> = prop(conn, NM, primary.as_str(), active, "Devices").unwrap_or_default();
    if let Some(dev) = devices.first() {
        net.device = prop(conn, NM, dev.as_str(), "org.freedesktop.NetworkManager.Device", "IpInterface")
            .filter(|s: &String| !s.is_empty())
            .or_else(|| prop(conn, NM, dev.as_str(), "org.freedesktop.NetworkManager.Device", "Interface"))
            .unwrap_or_default();
    }
    if let Some(ip4) = prop::<OwnedObjectPath>(conn, NM, primary.as_str(), active, "Ip4Config").filter(|p| p.as_str() != "/") {
        let data: Vec<std::collections::HashMap<String, OwnedValue>> =
            prop(conn, NM, ip4.as_str(), "org.freedesktop.NetworkManager.IP4Config", "AddressData").unwrap_or_default();
        net.ip = data.first().and_then(|a| a.get("address")).and_then(|v| String::try_from(v.clone()).ok()).unwrap_or_default();
    }
    if net.ip.is_empty() {
        net.ip = "No IP".into();
    }
    net.kind = match kind.as_str() {
        "802-11-wireless" => NetType::Wifi,
        "802-3-ethernet" => NetType::Eth,
        "vpn" | "wireguard" | "tun" | "ppp" => NetType::Vpn,
        _ if ["tun", "tap", "wg", "ppp"].iter().any(|p| net.device.starts_with(p)) => NetType::Vpn,
        _ => NetType::Other,
    };
    if net.kind == NetType::Wifi
        && let Some(dev) = devices.first()
        && let Some(ap) = prop::<OwnedObjectPath>(conn, NM, dev.as_str(), "org.freedesktop.NetworkManager.Device.Wireless", "ActiveAccessPoint")
        && ap.as_str() != "/"
    {
        net.signal = prop(conn, NM, ap.as_str(), "org.freedesktop.NetworkManager.AccessPoint", "Strength").unwrap_or(0);
        let ssid: Vec<u8> = prop(conn, NM, ap.as_str(), "org.freedesktop.NetworkManager.AccessPoint", "Ssid").unwrap_or_default();
        if !ssid.is_empty() {
            net.name = String::from_utf8_lossy(&ssid).into_owned();
        }
    }
    net
}

/// Like NetworkStatus.formatRate: 1000-based, one decimal below 10.
fn format_rate(bytes_per_second: f64) -> String {
    let units = ["B/s", "kB/s", "MB/s", "GB/s"];
    let mut value = bytes_per_second;
    let mut i = 0;
    while value >= 1000.0 && i < units.len() - 1 {
        value /= 1000.0;
        i += 1;
    }
    if value >= 10.0 || i == 0 { format!("{} {}", value.round(), units[i]) } else { format!("{value:.1} {}", units[i]) }
}

fn counters(device: &str) -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/net/dev").ok()?;
    let line = text.lines().find(|l| l.trim_start().starts_with(&format!("{device}:")))?;
    let f: Vec<u64> = line.split(':').nth(1)?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    Some((*f.first()?, *f.get(8)?))
}

static REFRESH: std::sync::OnceLock<std::sync::mpsc::Sender<()>> = std::sync::OnceLock::new();

pub fn refresh() {
    if let Some(tx) = REFRESH.get() {
        let _ = tx.send(());
    }
}

pub fn spawn(hub: Arc<Hub>) {
    let Some(conn) = super::system() else { return };
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = REFRESH.set(tx.clone());

    // Any NetworkManager change: read again (bursts are coalesced below).
    let signals = tx.clone();
    crate::state::spawn("network-signals", move || {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(NM)
            .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
            .and_then(|b| b.member("PropertiesChanged"))
            .map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(64)) else { return };
        for _ in iter {
            let _ = signals.send(());
        }
    });

    let hub2 = hub.clone();
    crate::state::spawn("network", move || {
        let mut last_read = Instant::now() - Duration::from_secs(3600);
        let mut sample: Option<(String, u64, u64, Instant)> = None;
        let mut dirty = true;
        loop {
            // Coalesce: read at most once a second.
            if dirty && last_read.elapsed() >= Duration::from_secs(1) {
                let mut net = read(conn);
                let s = hub2.read();
                net.download = s.net.download.clone();
                net.upload = s.net.upload.clone();
                drop(s);
                hub2.set(|s| &mut s.net, net);
                last_read = Instant::now();
                dirty = false;
            }
            let viewing = hub2.is_open(PopupKind::Network);
            if viewing {
                let device = hub2.read().net.device.clone();
                let now = Instant::now();
                let rates = match (counters(&device), &sample) {
                    (Some((rx, tx)), Some((d, rx0, tx0, t0))) if *d == device => {
                        let dt = now.duration_since(*t0).as_secs_f64().max(0.001);
                        Some((format_rate(rx.saturating_sub(*rx0) as f64 / dt), format_rate(tx.saturating_sub(*tx0) as f64 / dt)))
                    }
                    _ => None,
                };
                sample = counters(&device).map(|(rx, tx)| (device.clone(), rx, tx, now));
                hub2.update(|s| {
                    let (d, u) = rates.clone().unzip();
                    let changed = s.net.download != d || s.net.upload != u;
                    s.net.download = d;
                    s.net.upload = u;
                    changed
                });
            } else if sample.is_some() {
                sample = None;
                hub2.update(|s| {
                    s.net.download = None;
                    s.net.upload = None;
                    true
                });
            }
            // Wi-Fi signal has no change signal worth following; a slow look.
            let wait = if viewing || dirty { Duration::from_secs(1) } else { Duration::from_secs(60) };
            match rx.recv_timeout(wait) {
                Ok(()) => dirty = true,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => dirty |= !viewing,
                Err(_) => return,
            }
        }
    });
    let _ = hub;
}
