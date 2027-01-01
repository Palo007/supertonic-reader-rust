//! The browser extension: it follows a hotkey read (now-playing), and it sends texts to read (the inbox).
use crate::{api::Api, clip::Grab, player::{Read, Timing}, win::Win};
use serde_json::{Value, json};
use std::{sync::mpsc, time::{Duration, SystemTime, UNIX_EPOCH}};

/// One queue, so the browser gets the events in order. A slow server must not hold up the read.
pub fn news(port: u16) -> mpsc::Sender<Value> {
    let (tx, rx) = mpsc::channel::<Value>();
    let api = Api::patient(port, 2);
    std::thread::Builder::new().name("now-playing".into()).spawn(move || for v in rx { api.post("/api/now-playing", &v).ok(); }).expect("start the now-playing thread");
    tx
}

/// Texts that the browser sends with "Read with Supertonic".
pub fn inbox(port: u16) -> async_channel::Receiver<Grab> {
    let (tx, rx) = async_channel::unbounded();
    let api = Api::patient(port, 10);
    std::thread::Builder::new().name("inbox".into()).spawn(move || {
        let mut wait = 1;
        while !tx.is_closed() {
            if !crate::server::ours() { std::thread::sleep(Duration::from_millis(500)); continue }
            // A short wait: when this program ends, the server still gives the next text to the old wait, and it is lost.
            match api.maybe("/api/read-inbox?wait=2") {
                Ok(item) => {
                    wait = 1;
                    let get = |k: &str| item[k].as_str().unwrap_or("").to_string();
                    if !get("text").is_empty() { tx.send_blocking(Grab { text: get("text"), html: get("html"), before: None }).ok(); }
                }
                Err(_) => { std::thread::sleep(Duration::from_secs(wait)); wait = (wait * 2).min(15) }
            }
        }
    }).expect("start the inbox thread");
    rx
}

fn now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() }
/// A new name for each read.
pub fn session() -> String { format!("{:08x}", (now() * 1e6) as u64 as u32) }

impl Win {
    /// `what`: start, pause, resume or stop. A read that is not from a hotkey tells nothing.
    /// After stop it is a normal read of the window: Play in the window opens no card.
    pub fn tell_page(&mut self, what: &str) {
        let Some(r) = &mut self.read else { return };
        let Some(session) = &r.key else { return };
        let mut v = json!({"event": what, "session": session, "at": now()});
        if what == "start" {
            v["segments"] = r.list.iter().map(|s| s.say.as_str()).collect();
            v["display"] = r.list.iter().map(|s| s.show.as_str()).collect();
        }
        if what == "stop" { r.key = None }
        self.news.send(v).ok();
    }
    /// The sentence that sounds now. `heard` and `length` are seconds of the clip.
    pub fn tell_sentence(&self, r: &Read, heard: f64, length: f64) {
        let Some(session) = &r.key else { return };
        let s = &r.list[r.idx];
        let words: Vec<&str> = s.say.split_whitespace().collect();
        let mut v = json!({"event": "segment", "session": session, "index": r.idx, "duration": length, "words": words, "at": now() - heard});
        // With the slow start the clip is longer than its word times say. Then the page guesses the words.
        if let Timing::Ready(t) = &s.timing && t.rows.len() == words.len() && (length - s.secs).abs() < 0.05 {
            v["rows"] = t.rows.iter().zip(&words).map(|(r, w)| json!({"w": w, "start": r.start, "end": r.end})).collect();
        }
        self.news.send(v).ok();
    }
}
