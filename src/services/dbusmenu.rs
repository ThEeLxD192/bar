//! Tray item menus (com.canonical.dbusmenu): read the layout when the menu
//! opens, send a click to the item that was picked.

use crate::state::Hub;
use std::collections::HashMap;
use std::sync::Arc;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

const IFACE: &str = "com.canonical.dbusmenu";

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Node {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    /// "checkmark" or "radio", with its state; "" for none.
    pub toggle: String,
    pub checked: bool,
    pub icon: String,
    pub children: Vec<Node>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Menu {
    pub bus: String,
    pub path: String,
    /// The tray item it belongs to.
    pub item: String,
    pub root: Node,
}

/// "_File" → "File"; "__" stays one underscore.
fn strip_mnemonic(label: &str) -> String {
    let mut out = String::new();
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn prop<'a>(props: &'a HashMap<String, Value<'a>>, key: &str) -> Option<&'a Value<'a>> {
    props.get(key).map(|v| match v {
        Value::Value(inner) => inner.as_ref(),
        v => v,
    })
}

/// One (ia{sv}av) layout entry.
fn parse(v: &Value) -> Option<Node> {
    let v = match v {
        Value::Value(inner) => inner.as_ref(),
        v => v,
    };
    let Value::Structure(s) = v else { return None };
    let fields = s.fields();
    let Value::I32(id) = fields.first()? else { return None };
    let props: HashMap<String, Value> = match fields.get(1)? {
        Value::Dict(d) => d.try_clone().ok()?.try_into().ok()?,
        _ => return None,
    };
    let str_prop = |k: &str| match prop(&props, k) {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    };
    let bool_prop = |k: &str| match prop(&props, k) {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    };
    let int_prop = |k: &str| match prop(&props, k) {
        Some(Value::I32(i)) => Some(*i),
        _ => None,
    };
    let visible = bool_prop("visible").unwrap_or(true);
    if !visible {
        return None;
    }
    let children = match fields.get(2)? {
        Value::Array(a) => a.iter().filter_map(parse).collect(),
        _ => Vec::new(),
    };
    Some(Node {
        id: *id,
        label: strip_mnemonic(&str_prop("label").unwrap_or_default()),
        enabled: bool_prop("enabled").unwrap_or(true),
        separator: str_prop("type").as_deref() == Some("separator"),
        toggle: str_prop("toggle-type").unwrap_or_default(),
        checked: int_prop("toggle-state") == Some(1),
        icon: str_prop("icon-name").unwrap_or_default(),
        children,
    })
}

fn fetch(bus: &str, path: &str) -> Option<Node> {
    let conn = super::session()?;
    // Some apps fill the menu only when asked.
    let _ = conn.call_method(Some(bus), path, Some(IFACE), "AboutToShow", &(0i32,));
    let reply = conn.call_method(Some(bus), path, Some(IFACE), "GetLayout", &(0i32, -1i32, Vec::<String>::new())).ok()?;
    let body = reply.body();
    let (_revision, layout): (u32, Layout) = body.deserialize().map_err(|e| log::info!("dbusmenu {bus}{path}: {e}")).ok()?;
    let root = Value::Structure(
        zbus::zvariant::StructureBuilder::new()
            .add_field(layout.0)
            .append_field(Value::from(layout.1.into_iter().map(|(k, v)| (k, Value::from(v))).collect::<HashMap<String, Value>>()))
            .append_field(Value::from(layout.2.into_iter().map(Value::from).collect::<Vec<Value>>()))
            .build()
            .ok()?,
    );
    parse(&root)
}

/// The top of GetLayout's answer; the children are variants holding the
/// same structure.
#[derive(serde::Deserialize, zbus::zvariant::Type)]
struct Layout(i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// Reads the menu of `item` into the state (`tray_menu`), off the main
/// thread; `then` runs after (it opens the popup).
pub fn open(hub: Arc<Hub>, item: &super::tray::Item) {
    use std::sync::atomic::{AtomicU64, Ordering};
    // Each request has a number: an answer that comes after a newer request
    // (two items right-clicked quickly) is dropped, not shown for the other.
    static LATEST: AtomicU64 = AtomicU64::new(0);
    let mine = LATEST.fetch_add(1, Ordering::AcqRel) + 1;
    let Some(path) = item.menu.clone() else {
        hub.update(|s| {
            s.tray_menu_failed = true;
            true
        });
        return;
    };
    let bus = item.bus.clone();
    let id = item.id.clone();
    crate::state::spawn("dbusmenu", move || {
        let menu = fetch(&bus, &path).map(|root| Menu { bus, path, item: id, root });
        if LATEST.load(Ordering::Acquire) != mine {
            return;
        }
        hub.update(|s| {
            s.tray_menu_failed = menu.is_none();
            s.tray_menu = menu;
            true
        });
    });
}

/// The item `id` was picked.
pub fn clicked(menu: &Menu, id: i32) {
    let (bus, path) = (menu.bus.clone(), menu.path.clone());
    crate::state::spawn("dbusmenu-event", move || {
        let Some(conn) = super::session() else { return };
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        if let Err(e) = conn.call_method(Some(bus.as_str()), path.as_str(), Some(IFACE), "Event", &(id, "clicked", Value::from(0i32), time)) {
            log::info!("dbusmenu click: {e}");
        }
    });
}
