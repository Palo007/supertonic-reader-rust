//! One read: sentences, sound files, word times and the player buttons.
use crate::{audio::{Cmd, join_wavs}, doc, stretch::Ramp, win::{SUM_LIMIT, Win}, words::{self, Block, Row}};
use gpui::*;
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf, rc::Rc, sync::Arc, time::{Duration, Instant}};

/// Word times of one sentence, with the map from a row to the words on the screen.
pub struct Times { pub rows: Vec<Row>, map: Option<Vec<Vec<usize>>> }

/// `Guess` marks the words by their length until the exact times are here (about 2 s for the first sentence).
pub enum Timing { None, Guess(Rc<Times>), Ready(Rc<Times>) }

pub struct Sentence {
    /// What the voice says (numbers as words), and what the screen shows.
    pub say: String,
    pub show: String,
    pub lang: String,
    pub pause: f64,
    pub clip: Option<PathBuf>,
    pub bad: Option<String>,
    pub voice: String,
    /// What the server was asked for. The word times need the same style and steps.
    ask: Value,
    pub speed: f64,
    pub secs: f64,
    pub timing: Timing,
}

pub struct Read {
    pub run: u64,
    dir: Arc<Dir>,
    pub list: Vec<Sentence>,
    pub blocks: Rc<Vec<Block>>,
    pub scroll: ListState,
    pub idx: usize,
    pub playing: bool,
    pub waiting: bool,
    pub marked: Vec<usize>,
    /// The sentence and word that the reader has scrolled to.
    pub seen: (usize, usize),
    pub hand_scroll: Option<Instant>,
    /// The sound now in the speaker.
    sound: Option<u64>,
    /// The pause between two sentences ends here.
    gap: Option<Instant>,
    loading: bool,
    heard: f64,
    words_heard: usize,
    history: Option<Value>,
    /// Language of this read. An entry of the history has its own.
    lang: String,
    /// "From History · …", when the read is not the text of the editor.
    pub from: Option<String>,
    reported: f64,
    /// The name of a hotkey read. The browser extension follows it, and it has a card.
    pub key: Option<String>,
    /// A hotkey read: only the next sentences are made, and after Stop none. So a stop costs nothing, and a new speed works soon.
    lazy: bool,
    /// The sentence that the browser knows of.
    told: Option<u64>,
    pub detected: String,
    pub removed: u64,
    pub caps: u64,
    pub synth: f64,
    pub audio: f64,
    pub bytes: u64,
}

impl Read {
    pub fn ready(&self) -> usize { self.list.iter().filter(|s| s.clip.is_some()).count() }
    pub fn failed(&self) -> usize { self.list.iter().filter(|s| s.bad.is_some()).count() }
    /// Stopped by Pause, not by Stop or at the end.
    pub fn held(&self) -> bool { !self.playing && self.idx < self.list.len() && (self.sound.is_some() || self.waiting || self.idx > 0) }
    /// Play after an error: try the bad sentences again.
    fn again(&mut self) { for s in &mut self.list { s.bad = None } }
    pub fn done(&self) -> bool { self.ready() + self.failed() == self.list.len() }
    /// "audio 12.3 s · made in 4.5 s · …"
    pub fn meta(&self) -> String {
        let mut out = vec![];
        if self.audio > 0. {
            out.push(format!("audio {:.1} s", self.audio));
            out.push(format!("made in {:.1} s", self.synth));
            out.push(format!("RTF {:.3}", self.synth / self.audio));
            out.push(format!("{} KB", self.bytes / 1024));
        }
        if self.removed > 0 { out.push(format!("skipped {} emoji/symbol(s)", self.removed)) }
        if self.caps > 0 { out.push(format!("normalized {} caps word(s)", self.caps)) }
        if self.failed() > 0 {
            let why = self.list.iter().find_map(|s| s.bad.as_deref()).unwrap_or("");
            out.push(format!("{} sentence(s) failed: {}", self.failed(), why.chars().take(200).collect::<String>()))
        }
        if !self.done() && self.audio > 0. {
            let count = |done: bool| self.list.iter().filter(|s| s.clip.is_some() == done && s.bad.is_none()).map(|s| s.say.split_whitespace().count()).sum::<usize>() as f64;
            out.push(format!("timing estimate ~{:.0} s", self.audio + count(false) * self.audio / count(true).max(1.)));
        }
        out.join(" · ")
    }
}

/// Sound files live here, not in memory. Each window has its own folder.
pub fn folder() -> PathBuf { std::env::temp_dir().join(format!("supertonic-window-{}", std::process::id())) }

/// Remove the sound files of windows that crashed.
pub fn sweep() {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    for d in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let Some(pid) = d.file_name().to_str().and_then(|n| n.strip_prefix("supertonic-window-")?.parse::<u32>().ok()) else { continue };
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() { std::fs::remove_dir_all(d.path()).ok(); } else { unsafe { CloseHandle(h) }; }
    }
}

/// The sound files of one read. They go away when the read, its last server call and a WAV save are all done with them.
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) { let d = std::mem::take(&mut self.0); std::thread::spawn(move || std::fs::remove_dir_all(d).ok()); }
}

impl Win {
    pub fn reading(&self) -> bool { self.read.as_ref().is_some_and(|r| r.playing) }

    // ---- start ----------------------------------------------------------------------------

    pub fn speak(&mut self, history: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() { return }
        let (text, fence) = doc::markdown(self.ed.read(cx));
        let log = history.then(|| json!({"origin": "web", "action": "speak", "algorithm": self.set["summarize_algorithm"].as_str().unwrap_or(""), "text": text}));
        self.read_text(text, fence, log, String::new(), None, cx);
    }
    /// Read any text. `log` is the entry for the history. An empty `lang` takes the language of the window.
    pub fn read_text(&mut self, text: String, fence: bool, log: Option<Value>, lang: String, from: Option<String>, cx: &mut Context<Self>) {
        if self.busy.is_some() { return }
        let key = std::mem::take(&mut self.keys.next).then(crate::chrome::session);
        self.hush(cx);
        let lang = if lang.is_empty() || lang == "auto" { self.lang.clone() } else { lang };
        (self.error, self.too_long, self.fence) = (if log.is_some() { None } else { self.error.take() }, false, fence);
        if text.is_empty() { self.error = Some("Type or paste some text first.".into()); return cx.notify() }
        let n = text.chars().count();
        if n > SUM_LIMIT { self.error = Some(format!("The text has {n} characters. The server reads at most {SUM_LIMIT} at a time. Nothing was read.")); return cx.notify() }
        self.leave(cx);
        self.read = None;
        self.saved_wav = None;
        self.runs += 1;
        let run = self.runs;
        self.busy = Some("Splitting…");
        let times = self.exact_times();
        let body = json!({"text": text, "lang": lang, "voice": self.voice, "timings": times});
        self.call(cx, move |api| {
            let id = log.and_then(|log| api.post("/api/history", &log).ok()).map(|h| h["id"].clone()).filter(|v| !v.is_null());
            (api.post("/api/segments", &body), id)
        }, move |w, (r, id), cx| {
            // Stop dropped it. Something new can be in work by now.
            if run != w.runs || w.dropped == run { return }
            w.busy = None;
            match r {
                Ok(d) => w.begin(run, d, (id, lang, from, key), cx),
                Err(e) => { if key.is_some() { crate::desk::bubble(&format!("Nothing was read: {e}")) } w.error = Some(format!("Failed: {e}")) }
            }
            cx.notify();
        });
        cx.notify();
    }

    fn begin(&mut self, run: u64, d: Value, (history, lang, from, key): (Option<Value>, String, Option<String>, Option<String>), cx: &mut Context<Self>) {
        let texts = |k: &str| d[k].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect::<Vec<_>>()).unwrap_or_default();
        let (say, show, langs) = (texts("segments"), texts("display"), texts("langs"));
        if say.is_empty() { self.error = Some("There is nothing to read in this text.".into()); return }
        let pauses: Vec<f64> = (0..say.len()).map(|i| d["pauses"][i].as_f64().unwrap_or(1.)).collect();
        let list: Vec<Sentence> = say.into_iter().enumerate().map(|(i, say)| {
            let show = show.get(i).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| say.clone());
            let rows = words::rows(&d["timings"][i]);
            let timing = if rows.is_empty() { Timing::None } else { Timing::Ready(times(rows, &show)) };
            Sentence { say, show, lang: langs.get(i).cloned().unwrap_or_default(), pause: pauses[i], clip: None, bad: None, voice: String::new(), ask: Value::Null, speed: 1., secs: 0., timing }
        }).collect();
        let mut used: Vec<&str> = list.iter().map(|s| s.lang.as_str()).filter(|l| !l.is_empty()).collect();
        used.sort_unstable();
        used.dedup();
        let tags: HashMap<usize, String> = if used.len() > 1 { list.iter().enumerate().map(|(i, s)| (i, s.lang.clone())).collect() } else { HashMap::new() };
        let shows: Vec<String> = list.iter().map(|s| s.show.clone()).collect();
        let blocks = Rc::new(words::flow(&shows, &pauses, &tags));
        let detected = d["detected_lang"].as_str().unwrap_or("").to_string();
        self.read = Some(Read {
            run, dir: Arc::new(Dir(folder().join(run.to_string()))), scroll: ListState::new(blocks.len(), ListAlignment::Top, px(200.)), blocks, list, idx: 0, playing: true, waiting: true, marked: vec![],
            seen: (usize::MAX, 0), hand_scroll: None, sound: None, gap: None, loading: false, heard: 0., words_heard: 0, history, lang, from, reported: 0., lazy: key.is_some(), key, told: None,
            removed: d["removed"].as_u64().unwrap_or(0), caps: d["caps_normalized"].as_u64().unwrap_or(0), detected, synth: 0., audio: 0., bytes: 0,
        });
        self.tell_page("start");
        self.play_current(cx);
        self.synth_next(cx);
        self.card_begin(cx);
    }

    // ---- sound from the server ------------------------------------------------------------

    /// One sentence at a time: from the spoken one to the end, then the ones before it.
    fn synth_next(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.read else { return };
        if r.loading { return }
        let n = r.list.len();
        let at = r.idx.min(n);
        let (next, old) = if !r.lazy { (at..n, 0..at) } else if r.playing || r.held() { (at..(at + 3).min(n), 0..0) } else { return };
        let Some(i) = next.chain(old).find(|i| r.list[*i].clip.is_none() && r.list[*i].bad.is_none()) else { return };
        let own = r.list[i].lang.clone();
        let base = r.lang.clone();
        let lang = if own.is_empty() { base.clone() } else { own };
        // The text in the window can have another language, and its voice can be on now.
        if r.lazy || base == "auto" { self.voice_for(&lang) }
        let mut body = json!({"text": self.read.as_ref().unwrap().list[i].say, "lang": lang, "voice": self.voice, "total_steps": self.steps(), "speed": self.speed});
        self.add_style(&mut body);
        let r = self.read.as_mut().unwrap();
        r.loading = true;
        (r.list[i].voice, r.list[i].speed, r.list[i].ask) = (self.voice.clone(), self.speed, body.clone());
        let (run, dir) = (r.run, r.dir.clone());
        self.call(cx, move |api| {
            let clip = api.speak(&body)?;
            let path = dir.0.join(format!("{i}.wav"));
            let save = || { std::fs::create_dir_all(&dir.0)?; std::fs::write(&path, &clip.wav) };
            save().map_err(|e| format!("the sound file cannot be saved ({e})"))?;
            let bytes = clip.wav.len() as u64;
            Ok::<_, String>((path, bytes, clip.backend, clip.lang, clip.synth, clip.audio, clip.speed))
        }, move |w, got, cx| {
            let Some(r) = w.read.as_mut().filter(|r| r.run == run) else { return };
            r.loading = false;
            match got {
                Ok((path, bytes, backend, lang, synth, audio, speed)) => {
                    let s = &mut r.list[i];
                    s.clip = Some(path);
                    s.secs = audio;
                    if speed > 0. { s.speed = speed }
                    if r.detected.is_empty() { r.detected = lang }
                    r.synth += synth; r.audio += audio; r.bytes += bytes;
                    w.made_by = backend;
                }
                Err(e) => r.list[i].bad = Some(e),
            }
            let (idx, stuck) = (r.idx, r.playing && r.waiting);
            if stuck { w.play_current(cx) }
            if i == idx || i == idx + 1 { w.ask_times(i, cx) }
            w.synth_next(cx);
            cx.notify();
        });
    }
    fn steps(&self) -> u64 { self.set["total_steps"].as_u64().unwrap_or(8) }
    fn add_style(&self, body: &mut Value) {
        if self.style_list().is_empty() || self.style.is_empty() { return }
        body["style"] = json!(self.style);
        if !self.pace.is_empty() { body["pace"] = json!(self.pace) }
    }
    pub fn style_list(&self) -> &[Value] { self.engine()["capabilities"]["styles"].as_array().map_or(&[], Vec::as_slice) }

    // ---- word times -----------------------------------------------------------------------

    fn exact_times(&self) -> bool { self.flag("word_highlight") && self.flag("word_timing_accurate") }

    fn ask_times(&mut self, k: usize, cx: &mut Context<Self>) {
        if !self.flag("word_highlight") { return }
        let exact = self.exact_times();
        let fixed = self.lang.clone();
        let Some(r) = self.read.as_mut() else { return };
        let Some(s) = r.list.get_mut(k) else { return };
        if s.clip.is_none() || !matches!(s.timing, Timing::None) { return }
        if !exact {
            s.timing = Timing::Ready(times(words::estimate(&s.show, s.secs), &s.show));
            return;
        }
        // The server wants a real language here, never "auto".
        let lang = [&s.lang, &r.detected, &fixed].into_iter().find(|l| !l.is_empty() && *l != "auto").cloned().unwrap_or("en".into());
        s.timing = Timing::Guess(times(words::estimate(&s.show, s.secs), &s.show));
        let run = r.run;
        let mut body = s.ask.clone();
        (body["lang"], body["speed"]) = (json!(lang), json!(s.speed));
        self.call(cx, move |api| api.post("/api/timings", &body), move |w, got, cx| {
            let Some(r) = w.read.as_mut().filter(|r| r.run == run) else { return };
            match got {
                Ok(d) => {
                    let rows = words::rows(&d["timings"]);
                    let s = &mut r.list[k];
                    // No rows is normal: then only the sentence is marked, no words.
                    s.timing = Timing::Ready(times(rows, &s.show));
                }
                Err(_) => { r.list[k].timing = Timing::Ready(times(vec![], "")); w.error = Some(format!("Segment {} timings unavailable — continuing segment-only.", k + 1)) }
            }
            cx.notify();
        });
    }

    // ---- player ---------------------------------------------------------------------------

    fn ramp(&self, target: f64) -> Option<Ramp> {
        let r = Ramp { target, threshold: self.num("ramp_threshold", 1.3), seconds: self.num("ramp_seconds", 4.) };
        (self.set["ramp_enabled"].as_bool().unwrap_or(false) && target > r.threshold && r.seconds > 0.).then_some(r)
    }

    fn play_current(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.read.as_mut() else { return };
        while r.idx < r.list.len() && r.list[r.idx].bad.is_some() { r.idx += 1 }
        r.marked.clear();
        r.gap = None;
        if r.idx >= r.list.len() {
            (r.playing, r.waiting) = (false, false);
            // The window can be closed, so an error must not be silent.
            if r.key.is_some() && let Some(e) = r.list.iter().find_map(|s| s.bad.as_ref()) { crate::desk::bubble(&format!("{} of {} sentences were not read: {e}", r.failed(), r.list.len())) }
            self.report(true, cx);
            self.tell_page("stop");
            self.card_close(cx);
            return cx.notify();
        }
        let s = &r.list[r.idx];
        r.waiting = s.clip.is_none();
        if let Some(path) = s.clip.clone() {
            let (idx, heard, speed) = (r.idx, r.heard, s.speed);
            let ramp = self.ramp(speed);
            self.sounds += 1;
            let id = self.sounds;
            self.read.as_mut().unwrap().sound = Some(id);
            self.audio.send(Cmd::Play { id, path, ramp, heard });
            self.ask_times(idx, cx);
            self.ask_times(idx + 1, cx);
            self.start_clock(cx);
        }
        cx.notify();
    }

    /// Looks at the sound 100 times a second while something plays. It draws only when the mark moves.
    fn start_clock(&mut self, cx: &mut Context<Self>) {
        if self.ticking { return }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(10)).await;
                let go = this.update(cx, |w, cx| {
                    w.tick(cx);
                    let go = w.read.as_ref().is_some_and(|r| r.playing && (r.sound.is_some() || r.gap.is_some()));
                    w.ticking = go;
                    go
                });
                if go.ok() != Some(true) { break }
            }
        }).detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let gap = self.num("gap", 0.3);
        let Some(r) = self.read.as_mut().filter(|r| r.playing) else { return };
        if r.gap.is_some_and(|t| Instant::now() >= t) {
            r.idx += 1;
            self.play_current(cx);
            return self.synth_next(cx);
        }
        let st = self.audio.status();
        if r.sound != Some(st.id) { return }
        if let Some(e) = st.error {
            // Like a pause, so Play and the pause key try this sentence again.
            (r.sound, r.playing, r.waiting) = (None, false, true);
            if r.key.is_some() { crate::desk::bubble(&format!("The sound does not play: {e}")) }
            self.error = Some(e);
            self.tell_page("stop");
            self.card_close(cx);
            return cx.notify();
        }
        if st.length > 0. && r.told != r.sound {
            r.told = r.sound;
            if let Some(r) = &self.read { self.tell_sentence(r, st.heard, st.length) }
        }
        let Some(r) = self.read.as_mut() else { return };
        let s = &r.list[r.idx];
        if st.ended {
            r.heard += st.length;
            r.words_heard += s.say.split_whitespace().count();
            r.sound = None;
            r.marked.clear();
            r.gap = Some(Instant::now() + Duration::from_secs_f64(if r.idx + 1 < r.list.len() { gap * s.pause } else { 0. }));
            return cx.notify();
        }
        let (Timing::Ready(t) | Timing::Guess(t)) = &s.timing else { return };
        let now = words::marked(&t.rows, t.map.as_ref(), words::split(&s.show).len(), st.media, &r.marked);
        if now != r.marked {
            if let Some(log) = &mut self.trace { log.push((Instant::now(), r.idx, st.media, now.clone())) }
            r.marked = now;
            cx.notify();
        }
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.read.as_mut() else { return };
        if r.playing {
            r.playing = false;
            if r.gap.take().is_some() { r.idx += 1 }
            self.audio.send(Cmd::Pause);
            self.report(false, cx);
            self.tell_page("pause");
        } else {
            r.playing = true;
            // After its end a hotkey read is a normal read: all sentences are made, so it can be saved.
            if r.key.is_none() { r.lazy = false }
            r.again();
            if r.idx >= r.list.len() { r.idx = 0 }
            if r.sound.is_some() { self.audio.send(Cmd::Resume); self.start_clock(cx) } else { self.play_current(cx); self.synth_next(cx) }
            self.tell_page("resume");
        }
        cx.notify();
    }

    /// Take the sound out of the speaker, but count what was heard.
    fn cut_sound(&mut self) {
        let st = self.audio.status();
        if let Some(r) = self.read.as_mut() {
            if r.sound.take() == Some(st.id) { r.heard += st.heard }
            r.gap = None;
            r.marked.clear();
        }
        self.audio.send(Cmd::Stop);
    }
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.cut_sound();
        if let Some(r) = self.read.as_mut() { (r.playing, r.waiting) = (false, false) }
        self.report(false, cx);
        if let Some(r) = self.read.as_mut() { r.idx = 0 }
        self.tell_page("stop");
        self.card_close(cx);
        cx.notify();
    }
    pub fn jump(&mut self, to: isize, cx: &mut Context<Self>) {
        self.cut_sound();
        let Some(r) = self.read.as_mut() else { return };
        r.idx = to.clamp(0, r.list.len() as isize - 1) as usize;
        r.playing = true;
        r.again();
        r.hand_scroll = None;
        self.play_current(cx);
        self.synth_next(cx);
    }
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(r) = &self.read { self.jump(r.idx as isize + by, cx) }
    }
    /// Before a new read.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if self.read.is_none() { return }
        self.cut_sound();
        self.report(false, cx);
        self.tell_page("stop");
        // The next read can fail before it has a card. The old card must not stay on the screen.
        self.card_close(cx);
    }

    /// Tell the history how much was heard. Below 10 s it does not count.
    fn report(&mut self, finished: bool, cx: &mut Context<Self>) {
        let Some((path, body)) = self.report_body(finished) else { return };
        self.call(cx, move |api| api.json("PATCH", &path, Some(&body)), |_, r, _| if let Err(e) = r { eprintln!("history: {e}") });
    }
    fn report_body(&mut self, finished: bool) -> Option<(String, Value)> {
        let (st, speed) = (self.audio.status(), self.speed);
        let ramp = self.ramp(speed);
        let r = self.read.as_mut()?;
        let heard = r.heard + if r.sound == Some(st.id) { st.heard } else { 0. };
        let id = r.history.clone()?;
        if heard < 10. || (heard == r.reported && !finished) { return None }
        r.reported = heard;
        let id = id.as_str().map_or_else(|| id.to_string(), String::from);
        let body = json!({"playback": {"speed": speed, "heard_seconds": (heard * 10.).round() / 10., "words_heard": r.words_heard, "segments_played": r.idx.min(r.list.len()), "segments_total": r.list.len(),
            "finished": finished, "ramp_seconds": ramp.map(|r| r.seconds), "ramp_threshold": ramp.map(|r| r.threshold)}});
        Some((format!("/api/history/{id}"), body))
    }

    /// The window closes: send what is not saved yet, but do not wait long for the server.
    pub fn close(&mut self) {
        self.cut_sound();
        self.tell_page("stop");
        let bye = json!({"pid": std::process::id(), "leaving": true});
        let keys = self.keys.missing.is_some();
        let (heard, dirty, api) = (self.report_body(false), std::mem::take(&mut self.dirty), self.api.clone());
        if heard.is_none() && dirty.is_empty() && !keys { return }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if !dirty.is_empty() { api.post("/api/settings", &Value::Object(dirty)).ok(); }
            if let Some((path, body)) = heard { api.json("PATCH", &path, Some(&body)).ok(); }
            if keys { api.post("/api/hotkeys/alive", &bye).ok(); }
            tx.send(()).ok();
        });
        rx.recv_timeout(Duration::from_millis(700)).ok();
    }

    /// Self-check: each mark with its word, and how many ms after the exact start of the word it came (minus = too early).
    pub fn lateness(&self, log: &[(Instant, usize, f64, Vec<usize>)]) -> Vec<Value> {
        let Some(r) = &self.read else { return vec![] };
        let Some(t0) = log.first().map(|l| l.0) else { return vec![] };
        log.iter().filter(|l| !l.3.is_empty()).map(|(at, i, media, marked)| {
            let s = &r.list[*i];
            let all = words::split(&s.show);
            let text: Vec<&str> = marked.iter().filter_map(|k| all.get(*k).map(|x| &s.show[x.clone()])).collect();
            // Exact word starts, also for the marks that were still a guess.
            let starts: Vec<f64> = match &s.timing { Timing::Ready(t) => t.rows.iter().enumerate().filter(|(n, _)| t.map.as_ref().is_none_or(|m| m.get(*n).is_some_and(|m| m.iter().any(|k| marked.contains(k))))).map(|(_, w)| w.start).collect(), _ => vec![] };
            let start = starts.into_iter().min_by(|a, b| (a - media).abs().total_cmp(&(b - media).abs())).unwrap_or(f64::NAN);
            json!([(at.duration_since(t0).as_secs_f64() * 1000.).round(), i, text.join(" "), (media * 1000.).round(), ((media - start) * 1000.).round()])
        }).collect()
    }

    pub fn save_wav(&mut self, to: Option<&str>, cx: &mut Context<Self>) {
        let Some(r) = self.read.as_ref().filter(|r| r.done() && r.ready() > 0) else { return };
        let files: Vec<(PathBuf, f64)> = r.list.iter().filter_map(|s| Some((s.clip.clone()?, s.pause))).collect();
        let gap = self.num("gap", 0.3);
        let home = std::env::var("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).unwrap_or_default();
        // The self-check cannot press the buttons of the Windows dialog.
        if let Some(to) = to { self.saved_wav = Some(match join_wavs(&files, gap).and_then(|b| std::fs::write(to, b).map_err(|e| e.to_string())) { Ok(()) => format!("Saved: {to}"), Err(e) => e }); return cx.notify() }
        let dir = r.dir.clone();
        let ask = cx.prompt_for_new_path(&home, Some("speech.wav"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = ask.await else { return };
            let name = to.display().to_string();
            let done = cx.background_executor().spawn(async move { std::fs::write(&to, join_wavs(&files, gap)?).map_err(|e| e.to_string()) }).await;
            drop(dir);
            this.update(cx, |w, cx| {
                match done { Ok(()) => w.saved_wav = Some(format!("Saved: {name}")), Err(e) => w.error = Some(format!("The WAV file is not saved: {e}")) }
                cx.notify();
            }).ok();
        }).detach();
    }
}

fn times(rows: Vec<Row>, show: &str) -> Rc<Times> {
    let map = words::map(&rows, show);
    Rc::new(Times { rows, map })
}
