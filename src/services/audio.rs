//! Audio devices and application streams, from PipeWire through its
//! PulseAudio server (libpulse): followed through its subscription, so a
//! volume key or another mixer shows up at once. Volumes are on Pulse's
//! scale (what wpctl and pavucontrol show).

use crate::state::Hub;
use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::Context;
use pulse::context::subscribe::InterestMaskSet;
use pulse::mainloop::threaded::Mainloop;
use pulse::volume::ChannelVolumes;
use pulse::volume::Volume;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Default, Clone, PartialEq)]
pub struct Audio {
    /// Defaults (the bar's pill).
    pub sink: Option<Node>,
    pub source: Option<Node>,
    pub sinks: Vec<Node>,
    pub sources: Vec<Node>,
    /// Applications playing.
    pub streams: Vec<Stream>,
}

#[derive(Default, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub description: String,
    /// "Analog Stereo Output" and such.
    pub profile: String,
    /// 1.0 = 100 %.
    pub volume: f32,
    pub muted: bool,
}

#[derive(Default, Clone, PartialEq)]
pub struct Stream {
    pub index: u32,
    pub app: String,
    /// What groups streams of one program.
    pub app_key: String,
    pub media: String,
    pub volume: f32,
    pub muted: bool,
}

/// Which node an action is for.
#[derive(Clone, PartialEq, Debug)]
pub enum Which {
    Sink,
    Source,
    Stream(u32),
}

enum Msg {
    Ready,
    Failed,
    Changed,
    /// One of the four reads finished.
    Done,
    Volume(Which, f32),
    ToggleMute(Which),
    DefaultSink(String),
    DefaultSource(String),
}

static CMD: OnceLock<Sender<Msg>> = OnceLock::new();

fn send(msg: Msg) {
    if let Some(tx) = CMD.get() {
        let _ = tx.send(msg);
    }
}

pub fn set_volume(which: Which, volume: f32) {
    send(Msg::Volume(which, volume));
}

pub fn toggle_mute(which: Which) {
    send(Msg::ToggleMute(which));
}

pub fn set_default_sink(name: &str) {
    send(Msg::DefaultSink(name.to_owned()));
}

pub fn set_default_source(name: &str) {
    send(Msg::DefaultSource(name.to_owned()));
}

fn level(cv: &ChannelVolumes) -> f32 {
    cv.avg().0 as f32 / Volume::NORMAL.0 as f32
}

/// What a read collects before it is published.
#[derive(Default)]
struct Partial {
    default_sink: String,
    default_source: String,
    sinks: Vec<Node>,
    sources: Vec<Node>,
    streams: Vec<Stream>,
    /// Channel layouts, to set a volume on every channel.
    volumes: HashMap<String, ChannelVolumes>,
    stream_volumes: HashMap<u32, ChannelVolumes>,
}

pub fn spawn(hub: Arc<Hub>) {
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let _ = CMD.set(tx.clone());
    crate::state::spawn("audio", move || {
        loop {
            run(&hub, &tx, &rx);
            // The server went away (restart of PipeWire): connect again.
            hub.set(|s| &mut s.audio, Audio::default());
            std::thread::sleep(Duration::from_secs(2));
            while rx.try_recv().is_ok() {}
        }
    });
}

fn run(hub: &Hub, tx: &Sender<Msg>, rx: &std::sync::mpsc::Receiver<Msg>) {
    let Some(mut ml) = Mainloop::new() else { return };
    let Some(mut ctx) = Context::new(&ml, "bar") else { return };
    let state_tx = tx.clone();
    // Callbacks run on libpulse's thread; they only post messages here.
    let ctx_ptr: *const Context = &ctx;
    let ctx_addr = ctx_ptr as usize;
    ctx.set_state_callback(Some(Box::new(move || {
        // SAFETY: the context outlives its callbacks (they are cleared
        // before it is dropped, at the end of `run`).
        let state = unsafe { (*(ctx_addr as *const Context)).get_state() };
        match state {
            pulse::context::State::Ready => {
                let _ = state_tx.send(Msg::Ready);
            }
            pulse::context::State::Failed | pulse::context::State::Terminated => {
                let _ = state_tx.send(Msg::Failed);
            }
            _ => {}
        }
    })));
    if ctx.connect(None, pulse::context::FlagSet::NOFAIL, None).is_err() {
        return;
    }
    ml.lock();
    if ml.start().is_err() {
        ml.unlock();
        return;
    }
    ml.unlock();

    let partial = Arc::new(Mutex::new(Partial::default()));
    let mut volumes: HashMap<String, ChannelVolumes> = HashMap::new();
    let mut stream_volumes: HashMap<u32, ChannelVolumes> = HashMap::new();
    let mut reading = 0;
    let mut dirty = false;

    let read = |ctx: &Context, ml: &mut Mainloop| -> usize {
        *partial.lock().unwrap() = Partial::default();
        ml.lock();
        let intro = ctx.introspect();
        let (p, t) = (partial.clone(), tx.clone());
        intro.get_server_info(move |info| {
            let mut p = p.lock().unwrap();
            p.default_sink = info.default_sink_name.as_deref().unwrap_or_default().to_owned();
            p.default_source = info.default_source_name.as_deref().unwrap_or_default().to_owned();
            let _ = t.send(Msg::Done);
        });
        let (p, t) = (partial.clone(), tx.clone());
        intro.get_sink_info_list(move |r| match r {
            ListResult::Item(i) => {
                let name = i.name.as_deref().unwrap_or_default().to_owned();
                let mut p = p.lock().unwrap();
                p.volumes.insert(name.clone(), i.volume);
                p.sinks.push(Node {
                    name,
                    description: i.description.as_deref().unwrap_or_default().to_owned(),
                    profile: i.proplist.get_str("device.profile.description").unwrap_or_default(),
                    volume: level(&i.volume),
                    muted: i.mute,
                });
            }
            _ => {
                let _ = t.send(Msg::Done);
            }
        });
        let (p, t) = (partial.clone(), tx.clone());
        intro.get_source_info_list(move |r| match r {
            // Monitors of outputs are not inputs.
            ListResult::Item(i) if i.monitor_of_sink.is_none() => {
                let name = i.name.as_deref().unwrap_or_default().to_owned();
                let mut p = p.lock().unwrap();
                p.volumes.insert(name.clone(), i.volume);
                p.sources.push(Node {
                    name,
                    description: i.description.as_deref().unwrap_or_default().to_owned(),
                    profile: i.proplist.get_str("device.profile.description").unwrap_or_default(),
                    volume: level(&i.volume),
                    muted: i.mute,
                });
            }
            ListResult::Item(_) => {}
            _ => {
                let _ = t.send(Msg::Done);
            }
        });
        let (p, t) = (partial.clone(), tx.clone());
        intro.get_sink_input_info_list(move |r| match r {
            ListResult::Item(i) if i.has_volume => {
                let get = |k: &str| i.proplist.get_str(k).filter(|s| !s.is_empty());
                let name = i.name.as_deref().unwrap_or_default().to_owned();
                let app = get("application.name").or_else(|| get("application.process.binary")).unwrap_or_else(|| {
                    if name.is_empty() { "Unknown application".into() } else { name.clone() }
                });
                let app_key = get("application.process.binary").or_else(|| get("application.name")).unwrap_or_else(|| name.clone());
                let mut p = p.lock().unwrap();
                p.stream_volumes.insert(i.index, i.volume);
                p.streams.push(Stream {
                    index: i.index,
                    app,
                    app_key,
                    media: get("media.name").unwrap_or_default(),
                    volume: level(&i.volume),
                    muted: i.mute,
                });
            }
            ListResult::Item(_) => {}
            _ => {
                let _ = t.send(Msg::Done);
            }
        });
        ml.unlock();
        4
    };

    for msg in rx.iter() {
        match msg {
            Msg::Ready => {
                let sub_tx = tx.clone();
                ml.lock();
                ctx.set_subscribe_callback(Some(Box::new(move |_, _, _| {
                    let _ = sub_tx.send(Msg::Changed);
                })));
                ctx.subscribe(
                    InterestMaskSet::SINK | InterestMaskSet::SOURCE | InterestMaskSet::SINK_INPUT | InterestMaskSet::SERVER,
                    |_| {},
                );
                ml.unlock();
                reading = read(&ctx, &mut ml);
            }
            Msg::Failed => break,
            Msg::Changed => {
                if reading > 0 {
                    dirty = true;
                } else {
                    reading = read(&ctx, &mut ml);
                }
            }
            Msg::Done => {
                reading = reading.saturating_sub(1);
                if reading > 0 {
                    continue;
                }
                let p = std::mem::take(&mut *partial.lock().unwrap());
                volumes = p.volumes;
                stream_volumes = p.stream_volumes;
                let audio = Audio {
                    sink: p.sinks.iter().find(|n| n.name == p.default_sink).cloned(),
                    source: p.sources.iter().find(|n| n.name == p.default_source).cloned(),
                    sinks: p.sinks,
                    sources: p.sources,
                    streams: p.streams,
                };
                hub.set(|s| &mut s.audio, audio);
                if std::mem::take(&mut dirty) {
                    reading = read(&ctx, &mut ml);
                }
            }
            Msg::Volume(which, v) => {
                let v = Volume((v.max(0.0) * Volume::NORMAL.0 as f32).round() as u32);
                let target = target(hub, &which);
                ml.lock();
                let mut intro = ctx.introspect();
                match (&which, target) {
                    (Which::Stream(i), _) => {
                        if let Some(mut cv) = stream_volumes.get(i).copied() {
                            let n = cv.len();
                            cv.set(n, v);
                            intro.set_sink_input_volume(*i, &cv, None);
                        }
                    }
                    (_, Some(name)) => {
                        if let Some(mut cv) = volumes.get(&name).copied() {
                            let n = cv.len();
                            cv.set(n, v);
                            if which == Which::Sink {
                                intro.set_sink_volume_by_name(&name, &cv, None);
                            } else {
                                intro.set_source_volume_by_name(&name, &cv, None);
                            }
                        }
                    }
                    _ => {}
                }
                ml.unlock();
            }
            Msg::ToggleMute(which) => {
                let s = hub.read();
                let current = match &which {
                    Which::Sink => s.audio.sink.as_ref().map(|n| (n.name.clone(), n.muted)),
                    Which::Source => s.audio.source.as_ref().map(|n| (n.name.clone(), n.muted)),
                    Which::Stream(i) => s.audio.streams.iter().find(|x| x.index == *i).map(|x| (String::new(), x.muted)),
                };
                drop(s);
                let Some((name, muted)) = current else { continue };
                ml.lock();
                let mut intro = ctx.introspect();
                match which {
                    Which::Sink => {
                        intro.set_sink_mute_by_name(&name, !muted, None);
                    }
                    Which::Source => {
                        intro.set_source_mute_by_name(&name, !muted, None);
                    }
                    Which::Stream(i) => {
                        intro.set_sink_input_mute(i, !muted, None);
                    }
                }
                ml.unlock();
            }
            Msg::DefaultSink(name) => {
                ml.lock();
                ctx.set_default_sink(&name, |_| {});
                ml.unlock();
            }
            Msg::DefaultSource(name) => {
                ml.lock();
                ctx.set_default_source(&name, |_| {});
                ml.unlock();
            }
        }
    }

    ml.lock();
    ctx.set_state_callback(None);
    ctx.set_subscribe_callback(None);
    ctx.disconnect();
    ml.unlock();
    ml.stop();
}

fn target(hub: &Hub, which: &Which) -> Option<String> {
    let s = hub.read();
    match which {
        Which::Sink => s.audio.sink.as_ref().map(|n| n.name.clone()),
        Which::Source => s.audio.source.as_ref().map(|n| n.name.clone()),
        Which::Stream(_) => None,
    }
}
