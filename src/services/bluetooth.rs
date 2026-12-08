//! Bluetooth from BlueZ over D-Bus: the adapter (power, discovery) and its
//! devices, followed through BlueZ's signals; actions (connect, pair,
//! forget, scan) run on a thread so the bar never waits for them.

use crate::state::Hub;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;

#[derive(Default, Clone, PartialEq)]
pub struct Bluetooth {
    /// None: no adapter.
    pub adapter: Option<Adapter>,
    pub devices: Vec<Device>,
}

#[derive(Clone, PartialEq)]
pub struct Adapter {
    pub path: String,
    pub powered: bool,
    pub discovering: bool,
    /// Turning on or off right now.
    pub busy: bool,
    /// rfkill blocks it.
    pub blocked: bool,
}

#[derive(Clone, PartialEq)]
pub struct Device {
    pub path: String,
    pub address: String,
    pub name: String,
    /// BlueZ's Name: empty for devices that only have an address.
    pub has_name: bool,
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    pub battery: Option<u8>,
    /// Connecting, disconnecting or pairing (asked from here).
    pub busy: Option<&'static str>,
}

impl Bluetooth {
    pub fn powered(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.powered)
    }
    pub fn any_connected(&self) -> bool {
        self.powered() && self.devices.iter().any(|d| d.connected)
    }
}

pub enum Cmd {
    Power(bool),
    Scan(bool),
    Connect(String),
    Disconnect(String),
    /// Pair, then trust and connect.
    Pair(String),
    Forget(String),
}

static CMD: OnceLock<Sender<Cmd>> = OnceLock::new();

pub fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(cmd);
    }
}

const BLUEZ: &str = "org.bluez";

type Objects = HashMap<OwnedObjectPath, HashMap<zbus::names::OwnedInterfaceName, HashMap<String, OwnedValue>>>;

fn get<T: TryFrom<OwnedValue>>(props: &HashMap<String, OwnedValue>, name: &str) -> Option<T> {
    props.get(name).and_then(|v| T::try_from(v.try_clone().ok()?).ok())
}

fn read(conn: &zbus::blocking::Connection, busy: &HashMap<String, &'static str>) -> Bluetooth {
    let objects: Objects = zbus::blocking::fdo::ObjectManagerProxy::new(conn, BLUEZ, "/")
        .ok()
        .and_then(|p| p.get_managed_objects().ok())
        .unwrap_or_default();
    let mut bt = Bluetooth::default();
    let mut paths: Vec<_> = objects.keys().collect();
    paths.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for path in paths {
        let ifaces = &objects[path];
        if let Some(a) = ifaces.iter().find(|(k, _)| k.as_str() == "org.bluez.Adapter1").map(|(_, v)| v) {
            if bt.adapter.is_none() {
                let state: String = get(a, "PowerState").unwrap_or_default();
                bt.adapter = Some(Adapter {
                    path: path.to_string(),
                    powered: get(a, "Powered").unwrap_or(false),
                    discovering: get(a, "Discovering").unwrap_or(false),
                    busy: state == "off-enabling" || state == "on-disabling",
                    blocked: state == "off-blocked",
                });
            }
        }
        if let Some(d) = ifaces.iter().find(|(k, _)| k.as_str() == "org.bluez.Device1").map(|(_, v)| v) {
            let address: String = get(d, "Address").unwrap_or_default();
            let name: Option<String> = get(d, "Name");
            let battery = ifaces.iter().find(|(k, _)| k.as_str() == "org.bluez.Battery1").and_then(|(_, b)| get::<u8>(b, "Percentage"));
            bt.devices.push(Device {
                path: path.to_string(),
                name: get(d, "Alias").or(name.clone()).unwrap_or_else(|| address.clone()),
                has_name: name.is_some_and(|n| !n.is_empty()),
                address,
                icon: get(d, "Icon").unwrap_or_default(),
                paired: get::<bool>(d, "Paired").unwrap_or(false) || get::<bool>(d, "Bonded").unwrap_or(false),
                connected: get(d, "Connected").unwrap_or(false),
                battery,
                busy: busy.get(&path.to_string()).copied(),
            });
        }
    }
    bt
}

fn call(conn: &zbus::blocking::Connection, path: &str, iface: &str, method: &str) -> zbus::Result<()> {
    conn.call_method(Some(BLUEZ), path, Some(iface), method, &()).map(|_| ())
}

fn set_prop(conn: &zbus::blocking::Connection, path: &str, iface: &str, name: &str, value: bool) {
    let proxy = zbus::blocking::Proxy::new(conn, BLUEZ, path.to_owned(), iface.to_owned());
    if let Err(e) = proxy.and_then(|p| p.set_property(name, value).map_err(Into::into)) {
        log::warn!("bluetooth {name}: {e}");
    }
}

pub fn spawn(hub: Arc<Hub>) {
    let Some(conn) = super::system() else { return };
    let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
    let _ = CMD.set(tx);
    let (wake_tx, wake_rx) = std::sync::mpsc::channel::<()>();
    let busy: Arc<std::sync::Mutex<HashMap<String, &'static str>>> = Default::default();

    // BlueZ signals (properties, devices found or gone): read again.
    let wake = wake_tx.clone();
    crate::state::spawn("bluetooth-signals", move || {
        let Ok(rule) = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(BLUEZ).map(|b| b.build()) else {
            return;
        };
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(256)) else { return };
        for _ in iter {
            let _ = wake.send(());
        }
    });

    // Actions: each on its own thread (Pair waits for the device).
    let busy_actions = busy.clone();
    let wake = wake_tx.clone();
    let hub_actions = hub.clone();
    crate::state::spawn("bluetooth-actions", move || {
        let scanning_since = Arc::new(std::sync::Mutex::new(None::<std::time::Instant>));
        for cmd in rx {
            let adapter = hub_actions.read().bt.adapter.as_ref().map(|a| a.path.clone());
            let Some(adapter) = adapter else { continue };
            let mark = |path: &str, what: Option<&'static str>| {
                let mut b = busy_actions.lock().unwrap();
                match what {
                    Some(w) => b.insert(path.to_owned(), w),
                    None => b.remove(path),
                };
                let _ = wake.send(());
            };
            match cmd {
                Cmd::Power(on) => set_prop(conn, &adapter, "org.bluez.Adapter1", "Powered", on),
                Cmd::Scan(on) => {
                    let method = if on { "StartDiscovery" } else { "StopDiscovery" };
                    if let Err(e) = call(conn, &adapter, "org.bluez.Adapter1", method) {
                        log::warn!("bluetooth {method}: {e}");
                    }
                    // A scan stops by itself after a minute.
                    if on {
                        let started = std::time::Instant::now();
                        *scanning_since.lock().unwrap() = Some(started);
                        let since = scanning_since.clone();
                        let adapter = adapter.clone();
                        crate::state::spawn("bluetooth-scan-limit", move || {
                            std::thread::sleep(Duration::from_secs(60));
                            if *since.lock().unwrap() == Some(started) {
                                let _ = call(conn, &adapter, "org.bluez.Adapter1", "StopDiscovery");
                            }
                        });
                    } else {
                        *scanning_since.lock().unwrap() = None;
                    }
                }
                Cmd::Connect(path) | Cmd::Disconnect(path) | Cmd::Pair(path) | Cmd::Forget(path)
                    if busy_actions.lock().unwrap().contains_key(&path) => {}
                Cmd::Connect(path) => {
                    mark(&path, Some("Connecting…"));
                    let busy = busy_actions.clone();
                    let wake = wake.clone();
                    crate::state::spawn("bluetooth-connect", move || {
                        if let Err(e) = call(conn, &path, "org.bluez.Device1", "Connect") {
                            log::warn!("bluetooth connect: {e}");
                        }
                        busy.lock().unwrap().remove(&path);
                        let _ = wake.send(());
                    });
                }
                Cmd::Disconnect(path) => {
                    mark(&path, Some("Disconnecting…"));
                    let busy = busy_actions.clone();
                    let wake = wake.clone();
                    crate::state::spawn("bluetooth-disconnect", move || {
                        let _ = call(conn, &path, "org.bluez.Device1", "Disconnect");
                        busy.lock().unwrap().remove(&path);
                        let _ = wake.send(());
                    });
                }
                Cmd::Pair(path) => {
                    mark(&path, Some("Pairing…"));
                    let busy = busy_actions.clone();
                    let wake = wake.clone();
                    crate::state::spawn("bluetooth-pair", move || {
                        match call(conn, &path, "org.bluez.Device1", "Pair") {
                            Ok(()) => {
                                set_prop(conn, &path, "org.bluez.Device1", "Trusted", true);
                                busy.lock().unwrap().insert(path.clone(), "Connecting…");
                                let _ = wake.send(());
                                let _ = call(conn, &path, "org.bluez.Device1", "Connect");
                            }
                            Err(e) => log::warn!("bluetooth pair: {e}"),
                        }
                        busy.lock().unwrap().remove(&path);
                        let _ = wake.send(());
                    });
                }
                Cmd::Forget(path) => {
                    let device = OwnedObjectPath::try_from(path.as_str()).ok();
                    if let Some(device) = device
                        && let Err(e) = conn.call_method(Some(BLUEZ), adapter.as_str(), Some("org.bluez.Adapter1"), "RemoveDevice", &(device,))
                    {
                        log::warn!("bluetooth forget: {e}");
                    }
                }
            }
        }
    });

    crate::state::spawn("bluetooth", move || {
        loop {
            let snapshot = busy.lock().unwrap().clone();
            hub.set(|s| &mut s.bt, read(conn, &snapshot));
            // Wait for a change, then let a burst settle.
            if wake_rx.recv().is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
            while wake_rx.try_recv().is_ok() {}
        }
    });
}
