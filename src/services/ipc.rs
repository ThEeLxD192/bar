//! Commands from outside (`bar ipc <target> <function>`), in place of
//! Quickshell's `qs ipc call`: keybinds open the clipboard, the screenshot
//! menu... One line of tab-separated words per connection, one line back.

use crate::state::Hub;
use crate::state::LoopEvent;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("bar.sock")
}

/// The client: sends the words, prints the answer; exit status 1 on error.
pub fn call(words: &[String]) -> i32 {
    let mut stream = match UnixStream::connect(socket_path()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("bar: not running ({e})");
            return 1;
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    if writeln!(stream, "{}", words.join("\t")).is_err() {
        return 1;
    }
    let mut answer = String::new();
    let _ = BufReader::new(stream).read_line(&mut answer);
    let answer = answer.trim_end();
    if answer == "ok" {
        return 0;
    }
    eprintln!("bar: {answer}");
    1
}

pub fn spawn(hub: Arc<Hub>) {
    let path = socket_path();
    if UnixStream::connect(&path).is_ok() {
        log::warn!("ipc: another bar is listening on {}", path.display());
        return;
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            log::warn!("ipc: {e}");
            return;
        }
    };
    crate::state::spawn("ipc", move || {
        for stream in listener.incoming().flatten() {
            let hub = hub.clone();
            std::thread::spawn(move || serve(&hub, stream));
        }
    });
}

fn serve(hub: &Hub, stream: UnixStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    let mut reader = BufReader::new(&stream);
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let words: Vec<String> = line.trim_end().split('\t').map(str::to_owned).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    hub.send(LoopEvent::Ipc(words, tx));
    let answer = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_else(|_| "no answer".into());
    let _ = writeln!(&stream, "{answer}");
}
