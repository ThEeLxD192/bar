//! Spotify over MPRIS (the media widget follows only Spotify): track, state
//! and controls, followed through its PropertiesChanged signals. The cover
//! is fetched once per track; the position is read once a second only
//! while the media popup shows it.

use crate::state::Hub;
use crate::state::PopupKind;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;
use std::time::Instant;
use zbus::zvariant::OwnedValue;

#[derive(Default, Clone, PartialEq)]
pub struct Media {
    pub player: Option<Player>,
    /// Cover of the current track (its URL, and the picture once fetched).
    pub art: Option<(String, Arc<egui::ColorImage>)>,
}

#[derive(Default, Clone, PartialEq)]
pub struct Player {
    pub bus_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub playing: bool,
    /// Microseconds.
    pub length: i64,
    pub position: i64,
    /// When `position` was read (it advances by itself while playing).
    pub position_at: Option<Instant>,
    pub can_control: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_play_pause: bool,
    /// None: the player does not support it.
    pub shuffle: Option<bool>,
    /// "None", "Track" or "Playlist"; None: not supported.
    pub loop_status: Option<String>,
}

impl Player {
    /// Where the track is now, in microseconds.
    pub fn position_now(&self) -> i64 {
        let extra = match (self.playing, self.position_at) {
            (true, Some(at)) => at.elapsed().as_micros() as i64,
            _ => 0,
        };
        (self.position + extra).min(self.length.max(0))
    }
}

pub enum Cmd {
    PlayPause,
    Next,
    Previous,
    Shuffle(bool),
    Loop(&'static str),
    /// Microseconds from the start.
    Seek(i64),
}

enum Msg {
    Changed,
    Cmd(Cmd),
}

static CMD: OnceLock<Sender<Msg>> = OnceLock::new();

pub fn send(cmd: Cmd) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(Msg::Cmd(cmd));
    }
}

/// The media popup opened: start following the position.
pub fn wake() {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(Msg::Changed);
    }
}

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

fn get<T: TryFrom<OwnedValue>>(map: &HashMap<String, OwnedValue>, key: &str) -> Option<T> {
    map.get(key).and_then(|v| T::try_from(v.try_clone().ok()?).ok())
}

fn find_spotify(conn: &zbus::blocking::Connection) -> Option<String> {
    let names = zbus::blocking::fdo::DBusProxy::new(conn).ok()?.list_names().ok()?;
    names.iter().map(|n| n.to_string()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.")).find(|n| {
        n.contains("spotify") || super::prop::<String>(conn, n, PATH, "org.mpris.MediaPlayer2", "Identity").is_some_and(|i| i == "Spotify")
    })
}

fn read(conn: &zbus::blocking::Connection, bus: &str) -> Option<Player> {
    let proxy = zbus::blocking::Proxy::new(conn, bus.to_owned(), PATH, PLAYER).ok()?;
    let all: HashMap<String, OwnedValue> = conn
        .call_method(Some(bus), PATH, Some("org.freedesktop.DBus.Properties"), "GetAll", &(PLAYER,))
        .ok()?
        .body()
        .deserialize()
        .ok()?;
    let meta: HashMap<String, OwnedValue> = get(&all, "Metadata").unwrap_or_default();
    let artist: Vec<String> = get(&meta, "xesam:artist").unwrap_or_default();
    let length = get::<i64>(&meta, "mpris:length").or_else(|| get::<u64>(&meta, "mpris:length").map(|v| v as i64)).unwrap_or(0);
    let _ = proxy;
    Some(Player {
        bus_name: bus.to_owned(),
        title: get(&meta, "xesam:title").unwrap_or_default(),
        artist: artist.join(", "),
        album: get(&meta, "xesam:album").unwrap_or_default(),
        art_url: get(&meta, "mpris:artUrl").unwrap_or_default(),
        playing: get::<String>(&all, "PlaybackStatus").is_some_and(|s| s == "Playing"),
        length,
        position: get(&all, "Position").unwrap_or(0),
        position_at: Some(Instant::now()),
        can_control: get(&all, "CanControl").unwrap_or(false),
        can_next: get(&all, "CanGoNext").unwrap_or(false),
        can_previous: get(&all, "CanGoPrevious").unwrap_or(false),
        can_play_pause: get::<bool>(&all, "CanPlay").unwrap_or(false) || get::<bool>(&all, "CanPause").unwrap_or(false),
        shuffle: get(&all, "Shuffle"),
        loop_status: get(&all, "LoopStatus"),
    })
}

/// The cover, made small: the bar shows it at 22 px, the popup at most 80.
fn fetch_art(url: &str) -> Option<Arc<egui::ColorImage>> {
    let bytes = if let Some(path) = url.strip_prefix("file://") {
        std::fs::read(path).ok()?
    } else {
        super::http().get(url).call().ok()?.body_mut().with_config().limit(8 << 20).read_to_vec().ok()?
    };
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(160, 160).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(Arc::new(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw())))
}

pub fn spawn(hub: Arc<Hub>) {
    let Some(conn) = super::session() else { return };
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let _ = CMD.set(tx.clone());

    // MPRIS changes, and players appearing or leaving.
    let signals = tx.clone();
    crate::state::spawn("media-signals", move || {
        let Ok(rule) = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).path(PATH).map(|b| b.build()) else {
            return;
        };
        let owners = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .and_then(|b| b.member("NameOwnerChanged"))
            .and_then(|b| b.arg0ns("org.mpris.MediaPlayer2"))
            .map(|b| b.build());
        let names = signals.clone();
        if let Ok(owners) = owners {
            crate::state::spawn("media-owners", move || {
                if let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(owners, conn, Some(16)) {
                    for _ in iter {
                        let _ = names.send(Msg::Changed);
                    }
                }
            });
        }
        let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(64)) else { return };
        for _ in iter {
            let _ = signals.send(Msg::Changed);
        }
    });

    let art_hub = hub.clone();
    let fetch_art_async = move |url: String| {
        let hub = art_hub.clone();
        crate::state::spawn("media-art", move || {
            let art = fetch_art(&url);
            hub.update(|s| {
                let current = s.media.player.as_ref().is_some_and(|p| p.art_url == url);
                match art {
                    Some(img) if current => {
                        s.media.art = Some((url, img));
                        true
                    }
                    _ => false,
                }
            });
        });
    };

    crate::state::spawn("media", move || {
        let mut bus: Option<String> = None;
        let mut fetched_url = String::new();
        loop {
            if bus.is_none() {
                bus = find_spotify(conn);
            }
            let player = bus.as_deref().and_then(|b| read(conn, b));
            if player.is_none() {
                bus = None;
            }
            if let Some(p) = &player
                && p.art_url != fetched_url
            {
                fetched_url = p.art_url.clone();
                if !p.art_url.is_empty() {
                    fetch_art_async(p.art_url.clone());
                }
            }
            hub.update(|s| {
                let art_stale = s.media.art.as_ref().is_some_and(|(u, _)| player.as_ref().is_none_or(|p| &p.art_url != u));
                // Position moves every read: compare without it.
                let strip = |p: &Option<Player>| p.clone().map(|p| Player { position: 0, position_at: None, ..p });
                let changed = strip(&s.media.player) != strip(&player) || art_stale;
                let viewing = s.open_popups.contains(&PopupKind::Media);
                if art_stale {
                    s.media.art = None;
                }
                if changed || viewing {
                    s.media.player = player.clone();
                }
                changed || viewing
            });
            let wait = if hub.is_open(PopupKind::Media) && player.is_some() { Duration::from_secs(1) } else { Duration::from_secs(3600) };
            match rx.recv_timeout(wait) {
                Ok(Msg::Changed) => {
                    // A burst of signals: one read.
                    std::thread::sleep(Duration::from_millis(30));
                    while let Ok(m) = rx.try_recv() {
                        if let Msg::Cmd(c) = m {
                            command(conn, bus.as_deref(), c);
                        }
                    }
                }
                Ok(Msg::Cmd(c)) => command(conn, bus.as_deref(), c),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return,
            }
        }
    });
}

fn command(conn: &zbus::blocking::Connection, bus: Option<&str>, cmd: Cmd) {
    let Some(bus) = bus else { return };
    let call = |method: &str| {
        if let Err(e) = conn.call_method(Some(bus), PATH, Some(PLAYER), method, &()) {
            log::warn!("media {method}: {e}");
        }
    };
    let set = |name: &str, value: zbus::zvariant::Value<'_>| {
        if let Err(e) = conn.call_method(Some(bus), PATH, Some("org.freedesktop.DBus.Properties"), "Set", &(PLAYER, name, value)) {
            log::warn!("media {name}: {e}");
        }
    };
    match cmd {
        Cmd::PlayPause => call("PlayPause"),
        Cmd::Next => call("Next"),
        Cmd::Previous => call("Previous"),
        Cmd::Shuffle(on) => set("Shuffle", on.into()),
        Cmd::Loop(status) => set("LoopStatus", status.into()),
        Cmd::Seek(to) => {
            // SetPosition needs the track id.
            let id: Option<zbus::zvariant::OwnedObjectPath> = super::prop::<HashMap<String, OwnedValue>>(conn, bus, PATH, PLAYER, "Metadata")
                .and_then(|m| get(&m, "mpris:trackid"));
            if let Some(id) = id
                && let Err(e) = conn.call_method(Some(bus), PATH, Some(PLAYER), "SetPosition", &(id, to))
            {
                log::warn!("media seek: {e}");
            }
        }
    }
}
