//! Battery of the wireless Razer mouse, read over hidraw with Razer's
//! feature reports (the packets openrazer sends; its kernel module does not
//! build for the EAC kernel). Once a minute: the mouse has no change
//! notifications.
//!
//! A mouse that is off or asleep does not answer, and an empty battery
//! cannot answer either: no answer means unknown (the pill hides), never 0 %.
//! /dev/hidraw* needs the udev rule
//!   KERNEL=="hidraw*", ATTRS{idVendor}=="1532", TAG+="uaccess"

use crate::state::Hub;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default, Clone, PartialEq)]
pub struct MouseBattery {
    /// None: no reading (no mouse, no permission, or no answer).
    pub percent: Option<u32>,
    pub charging: bool,
    pub name: String,
}

pub const LOW_PERCENT: u32 = 15;
const VENDOR: &str = "00001532";
/// Depends on the model; 0x1F is that of recent wireless mice.
const TRANSACTION_IDS: [u8; 3] = [0x1F, 0x3F, 0xFF];
const STATUS_BUSY: u8 = 0x01;
const STATUS_OK: u8 = 0x02;

/// _IOC(_IOC_READ | _IOC_WRITE, 'H', nr, size)
fn hidioc(nr: u64, size: u64) -> u64 {
    (3 << 30) | (size << 16) | ((b'H' as u64) << 8) | nr
}

fn packet(transaction_id: u8, class: u8, id: u8, size: u8) -> [u8; 91] {
    // Report id 0, then the 90-byte Razer report.
    let mut r = [0u8; 91];
    r[2] = transaction_id;
    r[6] = size;
    r[7] = class;
    r[8] = id;
    r[89] = r[3..89].iter().fold(0, |crc, b| crc ^ b);
    r
}

/// The answer's arguments, or None (asleep, unsupported, wrong id).
fn query(fd: i32, transaction_id: u8, class: u8, id: u8, size: u8) -> std::io::Result<Option<[u8; 80]>> {
    let mut buf = packet(transaction_id, class, id, size);
    if unsafe { libc::ioctl(fd, hidioc(0x06, 91) as _, buf.as_mut_ptr()) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(50));
        let mut resp = [0u8; 91];
        if unsafe { libc::ioctl(fd, hidioc(0x07, 91) as _, resp.as_mut_ptr()) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let r = &resp[1..];
        if r[0] == STATUS_BUSY {
            continue;
        }
        if r[0] == STATUS_OK && r[6] == class && r[7] == id {
            let mut args = [0u8; 80];
            args.copy_from_slice(&r[8..88]);
            return Ok(Some(args));
        }
        return Ok(None);
    }
    Ok(None)
}

/// hidraw nodes of Razer mice that take feature reports, with their names.
fn candidates() -> Vec<(String, String)> {
    let mut dirs: Vec<_> = std::fs::read_dir("/sys/class/hidraw").map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.sort();
    let mut found = Vec::new();
    for d in dirs {
        let (Ok(uevent), Ok(desc)) = (std::fs::read_to_string(d.join("device/uevent")), std::fs::read(d.join("device/report_descriptor"))) else {
            continue;
        };
        if !uevent.contains(&format!("HID_ID=0003:{VENDOR}:")) {
            continue;
        }
        // Generic Desktop / Mouse usage, and a Feature item somewhere.
        if !desc.windows(4).any(|w| w == [0x05, 0x01, 0x09, 0x02]) || !desc.contains(&0xb1) {
            continue;
        }
        let mut name = uevent.lines().find_map(|l| l.strip_prefix("HID_NAME=")).unwrap_or_default();
        while let Some(rest) = name.strip_prefix("Razer ") {
            name = rest;
        }
        let node = format!("/dev/{}", d.file_name().unwrap_or_default().to_string_lossy());
        found.push((node, if name.is_empty() { "Mouse".into() } else { name.to_owned() }));
    }
    found
}

fn read_node(node: &str) -> std::io::Result<Option<(u32, bool)>> {
    let file = std::fs::OpenOptions::new().read(true).write(true).open(node)?;
    let fd = file.as_raw_fd();
    for tid in TRANSACTION_IDS {
        // 0 is what a mouse that is off or asleep answers.
        if let Some(level) = query(fd, tid, 0x07, 0x80, 0x02)?
            && level[1] > 0
        {
            let charging = query(fd, tid, 0x07, 0x84, 0x02)?.is_some_and(|c| c[1] != 0);
            return Ok(Some(((level[1] as f32 / 255.0 * 100.0).round() as u32, charging)));
        }
    }
    Ok(None)
}

fn read() -> MouseBattery {
    let mut warned = false;
    for (node, name) in candidates() {
        match read_node(&node) {
            Ok(Some((percent, charging))) => return MouseBattery { percent: Some(percent), charging, name },
            Ok(None) => {}
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                if !warned {
                    log::warn!("mouse battery: no access to {node}; see the udev rule in services/mouse.rs");
                    warned = true;
                }
            }
            Err(_) => {}
        }
    }
    MouseBattery::default()
}

pub fn spawn(hub: Arc<Hub>) {
    crate::state::spawn("mouse", move || {
        // One notification when it gets low; again after charging or
        // rising above LOW_PERCENT + 5.
        let mut low_notified = false;
        loop {
            let m = read();
            if let Some(p) = m.percent {
                if m.charging || p > LOW_PERCENT + 5 {
                    low_notified = false;
                } else if p <= LOW_PERCENT && !low_notified {
                    low_notified = true;
                    super::exec_detached(&[
                        "notify-send",
                        "--app-name=Mouse",
                        "--icon=input-mouse",
                        "Mouse battery low",
                        &format!("{} is at {p}%. Plug it in to charge.", m.name),
                    ]);
                }
            }
            hub.set(|s| &mut s.mouse, m);
            std::thread::sleep(Duration::from_secs(60));
        }
    });
}
