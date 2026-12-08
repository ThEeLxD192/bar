//! The system tray: StatusNotifierItem over D-Bus.
//!
//! The bar is the StatusNotifierWatcher when the name is free (it was
//! Quickshell's job); if another program holds it, the bar is only a host
//! of that watcher. Either way it follows the items' signals to redraw
//! their icons, and forwards clicks (Activate, SecondaryActivate) and menus
//! (com.canonical.dbusmenu) to them.

use crate::state::Hub;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;

#[derive(Default, Clone, PartialEq)]
pub struct Tray {
    pub items: Vec<Item>,
}

#[derive(Clone, PartialEq)]
pub struct Item {
    /// "bus/path": how the watcher lists it.
    pub id: String,
    pub bus: String,
    pub path: String,
    pub title: String,
    pub icon_name: String,
    pub icon_theme_path: String,
    pub pixmap: Option<Arc<egui::ColorImage>>,
    /// "Passive" items are hidden.
    pub status: String,
    pub item_is_menu: bool,
    pub menu: Option<String>,
}

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";

enum Msg {
    Add(String),
    Remove(String),
    /// An item's signal: read it again (by the sender's unique name).
    Changed(String),
    /// A name lost its owner.
    Gone(String),
}

static TX: OnceLock<Sender<Msg>> = OnceLock::new();

/// "bus/path" from what an item registered with: a bus name, or a path
/// (then the bus is the sender).
fn item_id(service: &str, sender: &str) -> String {
    if service.starts_with('/') {
        format!("{sender}{service}")
    } else if service.contains('/') {
        service.to_owned()
    } else {
        format!("{service}/StatusNotifierItem")
    }
}

fn split_id(id: &str) -> (String, String) {
    match id.find('/') {
        Some(i) => (id[..i].to_owned(), id[i..].to_owned()),
        None => (id.to_owned(), "/StatusNotifierItem".to_owned()),
    }
}

struct Watcher {
    items: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str, #[zbus(header)] hdr: zbus::message::Header<'_>) {
        let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
        let id = item_id(service, &sender);
        {
            let mut items = self.items.lock().unwrap();
            if items.contains(&id) {
                return;
            }
            items.push(id.clone());
        }
        if let Some(tx) = TX.get() {
            let _ = tx.send(Msg::Add(id.clone()));
        }
        if let Some(conn) = super::session() {
            let _ = conn.emit_signal(None::<()>, WATCHER_PATH, WATCHER, "StatusNotifierItemRegistered", &(id,));
        }
    }

    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().unwrap().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

fn get<T: TryFrom<OwnedValue>>(map: &HashMap<String, OwnedValue>, key: &str) -> Option<T> {
    map.get(key).and_then(|v| T::try_from(v.try_clone().ok()?).ok())
}

/// The pixmap closest to 64 px (ARGB32, network byte order) as RGBA.
fn pixmap(list: Vec<(i32, i32, Vec<u8>)>) -> Option<Arc<egui::ColorImage>> {
    let (w, h, data) = list
        .into_iter()
        .filter(|(w, h, d)| *w > 0 && *h > 0 && d.len() >= (*w * *h * 4) as usize)
        .min_by_key(|(w, _, _)| (w - 64).abs())?;
    let mut rgba = Vec::with_capacity(data.len());
    for px in data.as_chunks::<4>().0.iter().take((w * h) as usize) {
        rgba.extend_from_slice(&[px[1], px[2], px[3], px[0]]);
    }
    Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)))
}

fn read_item(conn: &zbus::blocking::Connection, id: &str) -> Option<Item> {
    let (bus, path) = split_id(id);
    let all: HashMap<String, OwnedValue> = conn
        .call_method(Some(bus.as_str()), path.as_str(), Some("org.freedesktop.DBus.Properties"), "GetAll", &(ITEM,))
        .ok()?
        .body()
        .deserialize()
        .ok()?;
    let icon_name: String = get(&all, "IconName").unwrap_or_default();
    let pixmap = if icon_name.is_empty() { get::<Vec<(i32, i32, Vec<u8>)>>(&all, "IconPixmap").and_then(pixmap) } else { None };
    Some(Item {
        id: id.to_owned(),
        title: get(&all, "Title").unwrap_or_default(),
        icon_name,
        icon_theme_path: get(&all, "IconThemePath").unwrap_or_default(),
        pixmap,
        status: get(&all, "Status").unwrap_or_default(),
        item_is_menu: get(&all, "ItemIsMenu").unwrap_or(false),
        menu: get::<OwnedObjectPath>(&all, "Menu").map(|p| p.to_string()).filter(|p| p != "/"),
        bus,
        path,
    })
}

/// A click on an item: `method` is Activate, SecondaryActivate or
/// ContextMenu, at screen position (x, y).
pub fn activate(item: &Item, method: &'static str, x: i32, y: i32) {
    let (bus, path) = (item.bus.clone(), item.path.clone());
    crate::state::spawn("tray-activate", move || {
        let Some(conn) = super::session() else { return };
        if let Err(e) = conn.call_method(Some(bus.as_str()), path.as_str(), Some(ITEM), method, &(x, y)) {
            log::info!("tray {method}: {e}");
        }
    });
}

pub fn spawn(hub: Arc<Hub>) {
    let Some(conn) = super::session() else { return };
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let _ = TX.set(tx.clone());
    let items = Arc::new(Mutex::new(Vec::<String>::new()));

    // Watcher if the name is free, else a host of the one there is.
    let own_watcher = conn
        .object_server()
        .at(WATCHER_PATH, Watcher { items: items.clone() })
        .and_then(|_| conn.request_name_with_flags(WATCHER, zbus::fdo::RequestNameFlags::DoNotQueue.into()))
        .is_ok_and(|r| r == zbus::fdo::RequestNameReply::PrimaryOwner);
    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    let _ = conn.request_name(host.as_str());
    if own_watcher {
        // Items made before this watcher (it took over from another, which
        // quit) only register again on their own if they watch for a new
        // one; many don't. Their names say what they are: take them in.
        let adopt = std::thread::Builder::new().name("tray-adopt".into()).spawn(move || {
            let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(conn) else { return };
            let Ok(names) = dbus.list_names() else { return };
            for name in names.iter().map(|n| n.as_str()) {
                if name.starts_with("org.kde.StatusNotifierItem-") || name.starts_with("org.freedesktop.StatusNotifierItem-") {
                    let _ = conn.call_method(Some(WATCHER), WATCHER_PATH, Some(WATCHER), "RegisterStatusNotifierItem", &(name,));
                }
            }
        });
        if let Err(e) = adopt {
            log::warn!("tray: {e}");
        }
    }
    if !own_watcher {
        log::info!("tray: another program is the StatusNotifierWatcher; following it");
        let listed: Vec<String> = super::prop(conn, WATCHER, WATCHER_PATH, WATCHER, "RegisteredStatusNotifierItems").unwrap_or_default();
        for id in listed {
            let _ = tx.send(Msg::Add(id));
        }
        let _ = conn.call_method(Some(WATCHER), WATCHER_PATH, Some(WATCHER), "RegisterStatusNotifierHost", &(host.as_str(),));
        let watcher_tx = tx.clone();
        crate::state::spawn("tray-watcher", move || {
            let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(WATCHER).map(|b| b.build());
            let Ok(rule) = rule else { return };
            let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(32)) else { return };
            for msg in iter.flatten() {
                let header = msg.header();
                let member = header.member().map(|m| m.to_string()).unwrap_or_default();
                let Ok(id) = msg.body().deserialize::<String>() else { continue };
                let _ = watcher_tx.send(match member.as_str() {
                    "StatusNotifierItemRegistered" => Msg::Add(id),
                    _ => Msg::Remove(id),
                });
            }
        });
    }

    // Items' own signals (new icon, status, title...).
    let item_tx = tx.clone();
    crate::state::spawn("tray-items", move || {
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(ITEM).map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(64)) else { return };
        for msg in iter.flatten() {
            if let Some(sender) = msg.header().sender() {
                let _ = item_tx.send(Msg::Changed(sender.to_string()));
            }
        }
    });

    // Items leaving the bus.
    let gone_tx = tx.clone();
    crate::state::spawn("tray-owners", move || {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.member("NameOwnerChanged"))
            .map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(64)) else { return };
        for msg in iter.flatten() {
            if let Ok((name, _old, new)) = msg.body().deserialize::<(String, String, String)>()
                && new.is_empty()
            {
                let _ = gone_tx.send(Msg::Gone(name));
            }
        }
    });

    crate::state::spawn("tray", move || {
        // id -> unique bus name of its owner (signals come from it).
        let mut owners: HashMap<String, String> = HashMap::new();
        let mut list: Vec<Item> = Vec::new();
        let dbus = zbus::blocking::fdo::DBusProxy::new(conn).ok();
        let mut dirty: Vec<String> = Vec::new();
        while let Ok(first) = rx.recv() {
            let handle = |msg: Msg, list: &mut Vec<Item>, owners: &mut HashMap<String, String>, dirty: &mut Vec<String>| match msg {
                Msg::Add(id) => {
                    let (bus, _) = split_id(&id);
                    let owner = if bus.starts_with(':') {
                        Some(bus)
                    } else {
                        dbus.as_ref()
                            .and_then(|d| d.get_name_owner(zbus::names::BusName::try_from(bus.as_str()).ok()?).ok())
                            .map(|o| o.to_string())
                    };
                    if let Some(o) = owner {
                        owners.insert(id.clone(), o);
                    }
                    dirty.push(id);
                }
                Msg::Remove(id) => {
                    list.retain(|i| i.id != id);
                    owners.remove(&id);
                    items.lock().unwrap().retain(|i| *i != id);
                }
                Msg::Changed(sender) => {
                    dirty.extend(owners.iter().filter(|(_, o)| **o == sender).map(|(id, _)| id.clone()));
                }
                Msg::Gone(name) => {
                    let gone: Vec<String> =
                        owners.iter().filter(|(id, o)| **o == name || split_id(id).0 == name).map(|(id, _)| id.clone()).collect();
                    for id in gone {
                        list.retain(|i| i.id != id);
                        owners.remove(&id);
                        items.lock().unwrap().retain(|i| *i != id);
                        if own_watcher {
                            let _ = conn.emit_signal(None::<()>, WATCHER_PATH, WATCHER, "StatusNotifierItemUnregistered", &(id,));
                        }
                    }
                }
            };
            handle(first, &mut list, &mut owners, &mut dirty);
            // A burst (icons blinking, several items at once): one update.
            std::thread::sleep(Duration::from_millis(50));
            while let Ok(m) = rx.try_recv() {
                handle(m, &mut list, &mut owners, &mut dirty);
            }
            // In the order they came (the tray keeps registration order).
            let mut seen = std::collections::HashSet::new();
            dirty.retain(|id| seen.insert(id.clone()));
            for id in dirty.drain(..) {
                match read_item(conn, &id) {
                    Some(item) => match list.iter_mut().find(|i| i.id == id) {
                        Some(slot) => *slot = item,
                        None => list.push(item),
                    },
                    None => list.retain(|i| i.id != id),
                }
            }
            hub.set(|s| &mut s.tray.items, list.clone());
        }
    });
}
