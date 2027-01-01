//! State of the window: settings, voices, language and the calls that are not part of a read.
use crate::{api::Api, audio::Audio, doc, input::Input, parts::{Ask, Menu, Opt}, player::Read, tabs::{Tab, Tabs}};
use gpdoc::EditorView;
use gpui::{prelude::*, *};
use serde_json::{Map, Value, json};
use std::{cell::RefCell, collections::{HashMap, HashSet}, time::{Duration, Instant}};

pub const LANGS: [(&str, &str); 4] = [("auto", "Auto (EN/SK)"), ("sk", "Slovak"), ("en", "English"), ("cs", "Czech")];
const NO_START: &str = "The speech server does not start:";
const STARTING: &str = "The speech server starts. Please wait, this can take half a minute.";
const FIRST_TEXT: &str = "Dobrý deň, toto je test slovenskej syntézy reči.";
pub const SUM_LIMIT: usize = 50000;

/// Name of a setting, a list, a slider or a text box. For a setting it is the name in the old page.
pub type Id = &'static str;

pub struct Win {
    pub api: Api,
    pub audio: Audio,
    pub dark: bool,
    pub ed: Entity<EditorView>,
    /// The address box of a link is open.
    pub link: bool,
    pub cfg: Value,
    pub set: Value,
    pub offline: Option<String>,
    pub lang: String,
    pub voice: String,
    pub voices: Map<String, Value>,
    pub speed: f64,
    pub style: String,
    pub pace: String,
    /// The language that the voice choice is remembered for.
    pub eff_lang: String,
    pub hint: String,
    pub badge: Option<String>,
    pub made_by: String,
    pub keys: crate::keys::Keys,
    /// The read that Stop dropped before it began.
    pub dropped: u64,
    pub card: Option<WindowHandle<crate::card::Card>>,
    /// Number of the last card that was opened or closed.
    pub cards: u64,
    /// What the browser extension hears of a hotkey read.
    pub news: std::sync::mpsc::Sender<Value>,
    pub usage: Value,
    pub ffmpeg: Value,
    pub menu: Option<Menu>,
    /// The slider or the scroll bar that the mouse holds.
    pub drag: Option<Id>,
    pub handles: RefCell<HashMap<Id, FocusHandle>>,
    pub scrolls: RefCell<HashMap<Id, ScrollHandle>>,
    pub fields: HashMap<Id, Entity<Input>>,
    pub areas: HashMap<Id, crate::parts::Area>,
    pub at_root: FocusHandle,
    pub at_reader: FocusHandle,
    pub ask: Option<Ask>,
    pub note: Option<String>,
    pub note_time: Option<Task<()>>,
    /// Open folds.
    pub open: HashSet<Id>,
    /// Choices of this window (window.json).
    pub local: Map<String, Value>,
    pub tabs: Tabs,
    pub hist: crate::tabs::history::Hist,
    pub dict: crate::tabs::dict::Dict,
    pub long: crate::tabs::long::Long,
    pub sets: crate::tabs::settings::Sets,
    pub voc: crate::tabs::voices::Voices,
    /// Voices that the Voice boxes do not show.
    pub hide: HashSet<String>,
    pub pal: Option<crate::palette::Palette>,
    pub ear: crate::files::Ear,
    /// Answer of the self-check for the next file dialog.
    pub pick: Option<std::path::PathBuf>,
    pub busy: Option<&'static str>,
    pub error: Option<String>,
    pub too_long: bool,
    pub fence: bool,
    pub read: Option<Read>,
    pub runs: u64,
    pub sounds: u64,
    pub draws: u64,
    pub frame: Option<crate::frame::Made>,
    /// Block with the spoken sentence, and where its letters are.
    pub spoken: Option<(usize, TextLayout)>,
    pub ticking: bool,
    pub saved_wav: Option<String>,
    /// Self-check only: (time, sentence, clip time, marked words).
    pub trace: Option<Vec<(Instant, usize, f64, Vec<usize>)>>,
    pub dirty: Map<String, Value>,
    save: Option<Task<()>>,
    detect: Option<Task<()>>,
    revision: u64,
    /// The text box is empty.
    pub empty: bool,
    /// The server that this window started.
    /// The last starts of our server.
    boots: Vec<Instant>,
    /// The server worked once since the window is open.
    worked: bool,
    /// A start is on its way: no second one.
    booting: bool,
    pub port: u16,
    /// The server on our port belongs to another copy of the app.
    foreign: bool,
}

impl Win {
    pub fn new(port: u16, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ed = doc::open(FIRST_TEXT, cx);
        cx.observe(&ed, |w, ed, cx| {
            let r = ed.read(cx).editor().revision();
            if r != w.revision { w.revision = r; w.empty = doc::is_empty(ed.read(cx)); w.detect_soon(cx) }
            cx.notify();
        }).detach();
        window.focus(&ed.read(cx).focus_handle(cx), cx);
        let local = crate::parts::saved_local();
        let mut w = Self {
            api: Api::new(port), audio: Audio::new(), dark: local.get("dark").and_then(Value::as_bool).unwrap_or(matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)),
            ed, link: false, cfg: Value::Null, set: Value::Null, offline: Some("Looking for the speech server…".into()),
            lang: "auto".into(), voice: String::new(), voices: Map::new(), speed: 1., style: String::new(), pace: String::new(),
            eff_lang: String::new(), hint: String::new(), badge: None, made_by: String::new(), keys: crate::keys::Keys { off: std::env::args().any(|a| a == "--check"), ..Default::default() }, dropped: 0, card: None, cards: 0, news: crate::chrome::news(port), usage: Value::Null, ffmpeg: Value::Null,
            menu: None, drag: None, handles: Default::default(), scrolls: Default::default(), fields: HashMap::new(), areas: HashMap::new(), at_root: cx.focus_handle(), at_reader: cx.focus_handle().tab_index(60).tab_stop(true),
            ask: None, note: None, note_time: None, open: HashSet::new(), local, tabs: Tabs::default(), hist: Default::default(), dict: Default::default(), long: Default::default(), sets: Default::default(), voc: Default::default(), hide: HashSet::new(), pal: None, ear: Default::default(), pick: None, busy: None, error: None, too_long: false, fence: false,
            read: None, runs: 0, sounds: 0, draws: 0, frame: None, spoken: None, ticking: false, saved_wav: None, trace: None,
            dirty: Map::new(), save: None, detect: None, revision: 0, empty: FIRST_TEXT.is_empty(), boots: vec![], worked: false, booting: false, port, foreign: false,
        };
        w.boot(cx);
        // The editor has its own meaning for Enter and Ctrl+Enter, so take these keys before it does.
        let (me, own) = (cx.entity().downgrade(), window.window_handle());
        cx.intercept_keystrokes(move |e, window, cx| if window.window_handle() == own { me.update(cx, |w, cx| w.first_keys(&e.keystroke, window, cx)).ok(); }).detach();
        cx.spawn(async move |this, cx| {
            // A sign of life for the hotkeys, every 10 s, and a new try when the server was away.
            loop {
                let Ok(away) = this.update(cx, |w, cx| {
                    if w.offline.is_some() { w.load(cx) } else { w.beat(cx); if !w.dirty.is_empty() { w.flush(cx) } }
                    w.offline.is_some()
                }) else { break };
                cx.background_executor().timer(Duration::from_secs(if away { 2 } else { 10 })).await;
            }
        }).detach();
        w
    }

    /// Start the server, when nobody listens on the port.
    fn boot(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.booting, true) { return }
        let port = self.port;
        self.call(cx, move |_| crate::server::start(port), |w, r, cx| {
            w.booting = false;
            match r {
                Some(Ok(())) => { w.boots.push(Instant::now()); w.offline = Some(STARTING.into()) }
                Some(Err(e)) => w.offline = Some(format!("{NO_START} {e}")),
                None => {}
            }
            cx.notify();
        });
    }
    /// Our server worked and ended: start it again, but not for ever. True = it starts.
    fn boot_again(&mut self, cx: &mut Context<Self>) -> bool {
        self.boots.retain(|t| t.elapsed() < Duration::from_secs(300));
        let go = self.worked && crate::server::alive() == Some(false) && self.boots.len() < 3;
        if go { self.boot(cx) }
        go
    }
    /// The server was there, and now it does not answer. When it was ours and it ended, start it again.
    pub fn gone(&mut self, cx: &mut Context<Self>) {
        if self.offline.is_some() { return }
        crate::server::set_ours(false, false);
        self.offline = Some("The speech server does not answer. The window tries again.".into());
        self.boot_again(cx);
        cx.notify();
    }

    fn first_keys(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        if self.ask.is_some() { return }
        if self.pal_key(k, window, cx) { return cx.stop_propagation() }
        let m = &k.modifiers;
        match k.key.as_str() {
            "tab" if m.control && !m.shift && !m.alt => self.tab_next(window, cx),
            "," if m.control && !m.shift && !m.alt => { self.pal_close(window, cx); self.settings_open(window, cx) }
            "k" if m.control && !m.shift && !m.alt => self.pal_toggle(window, cx),
            "enter" if m.control && self.tabs.now == Tab::Quick => if self.offline.is_none() { self.speak_now(window, cx) },
            "v" if m.control && !m.shift && !m.alt && self.areas.get("ltext").is_some_and(|a| a.ed.read(cx).focus_handle(cx).is_focused(window)) => {
                if !cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| self.long_paste(t, cx)) { return }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Server work on a background thread, then the answer back in the window.
    pub fn call<R: Send + 'static>(&self, cx: &mut Context<Self>, work: impl FnOnce(&Api) -> R + Send + 'static, then: impl FnOnce(&mut Self, R, &mut Context<Self>) + 'static) {
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn(async move { work(&api) }).await;
            this.update(cx, |w, cx| then(w, r, cx)).ok();
        }).detach();
    }

    fn load(&self, cx: &mut Context<Self>) {
        let port = self.port;
        self.call(cx, move |api| {
            let ended = crate::server::alive() == Some(false);
            let cfg = match api.get(crate::api::WHO) {
                // It answers, but not like our server.
                Err(e) if !e.starts_with(crate::api::AWAY) && crate::server::alive() != Some(true) => Value::Null,
                other => other?,
            };
            let root = cfg["root"].as_str().unwrap_or("").to_string();
            let foreign = root.is_empty() || crate::server::foreign(port, &root);
            crate::server::set_ours(!foreign, ended);
            if foreign { return Ok(Err(root)) }
            Ok::<_, String>(Ok((cfg, api.get("/api/settings")?, api.get("/api/google-tts/usage").unwrap_or_default(), api.get("/api/ffmpeg").unwrap_or_default())))
        }, move |w, r, cx| {
            match r {
                Ok(Err(root)) => {
                    w.foreign = true;
                    w.offline = Some(if root.is_empty() { format!("Another program uses the port {port}. Close that program. Then this window starts its server.") }
                        else { format!("Another Supertonic runs now, from the folder {root}. Close it. Then this window starts its own server.") });
                }
                Ok(Ok((cfg, set, usage, ffmpeg))) => {
                    if w.offline.is_none() { return }
                    (w.offline, w.foreign, w.worked) = (None, false, true);
                    (w.cfg, w.usage, w.ffmpeg) = (cfg, usage, ffmpeg);
                    w.call(cx, |api| api.get("/api/packs").unwrap_or_default(), |w, p, cx| { w.voc.packs = p; cx.notify() });
                    w.models_watch(cx);
                    w.dict_load(cx);
                    w.long_load(cx);
                    w.take_settings(set, cx);
                }
                // Two tries can overlap. A late error of the first one changes nothing.
                Err(e) => if w.offline.is_some() {
                    // The other copy of the app is closed now.
                    if std::mem::take(&mut w.foreign) { return w.boot(cx) }
                    if w.boot_again(cx) { return }
                    w.offline = Some(match crate::server::alive() {
                        Some(true) => STARTING.into(),
                        Some(false) => format!("The speech server stopped. The reason is in {}", crate::server::log_file().display()),
                        None if w.offline.as_ref().is_some_and(|o| o.starts_with(NO_START)) => return,
                        // Somebody had the port at our start, and is gone now.
                        None => { w.boot(cx); format!("{e} The window tries again.") }
                    })
                },
            }
            cx.notify();
        });
    }

    // ---- settings -------------------------------------------------------------------------

    /// All settings as the server has them now. What is not saved yet stays.
    pub fn take_settings(&mut self, mut set: Value, cx: &mut Context<Self>) {
        let saved = self.boxes_saved(cx);
        for (k, v) in &self.dirty { set[k] = v.clone() }
        let s = |k: &str| set[k].as_str().unwrap_or("").to_string();
        self.lang = if LANGS.iter().any(|l| l.0 == s("lang")) { s("lang") } else { "auto".into() };
        self.voice = self.full_voice(&s("voice"));
        self.voices = set["voices"].as_object().cloned().unwrap_or_default();
        (self.speed, self.style, self.pace) = (set["speed"].as_f64().unwrap_or(1.), s("expressive_style"), s("expressive_pace"));
        self.hide = set["hidden_voices"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        self.set = set;
        self.keys_fit(cx);
        self.fit_speed();
        let lang = self.lang.clone();
        self.voice_for(&lang);
        self.detect_soon(cx);
        self.boxes_fresh(saved, cx);
        cx.notify();
    }
    /// "F1" -> "supertonic:F1"
    pub fn full_voice(&self, v: &str) -> String { if v.contains(':') { v.into() } else { format!("{}:{v}", self.cfg["default_engine"].as_str().unwrap_or("supertonic")) } }
    /// Save only what changed here, 250 ms after the last change.
    pub fn keep(&mut self, key: &str, v: Value, cx: &mut Context<Self>) {
        self.set[key] = v.clone();
        self.dirty.insert(key.into(), v);
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            this.update(cx, |w, cx| w.flush(cx)).ok();
        }));
        cx.notify();
    }
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        let sent = std::mem::take(&mut self.dirty);
        if sent.is_empty() { return }
        let body = Value::Object(sent.clone());
        self.sets.saves += 1;
        let mine = self.sets.saves;
        self.call(cx, move |api| api.post("/api/settings", &body), move |w, r, cx| match r {
            // The server answers with all values, some of them put right: a list in place of "sk, en".
            Ok(Value::Object(now)) if w.sets.saves == mine => {
                let saved = w.boxes_saved(cx);
                for (k, v) in now { if !w.dirty.contains_key(&k) { w.set[k] = v } }
                w.keys_fit(cx);
                w.boxes_fresh(saved, cx);
                cx.notify();
            }
            Ok(_) => {}
            Err(e) => w.unsaved(sent, e, cx),
        });
    }
    /// No server: keep the values and try again later. When the server said no, a second try does not help.
    pub fn unsaved(&mut self, sent: Map<String, Value>, e: String, cx: &mut Context<Self>) {
        if e.starts_with(crate::api::AWAY) {
            // A value that changed again after this send is newer, also when it is saved already.
            for (k, v) in sent { if self.set[&k] == v { self.dirty.entry(k).or_insert(v); } }
        }
        else { self.settings_again(cx) }
        self.complain(format!("Settings are not saved: {e}"), cx);
    }
    /// Read the settings from the server, so the window shows what is really saved.
    pub fn settings_again(&mut self, cx: &mut Context<Self>) { self.call(cx, |api| api.get("/api/settings"), |w, r, cx| if let Ok(set) = r { w.take_settings(set, cx) }) }
    pub fn complain(&mut self, text: String, cx: &mut Context<Self>) {
        if self.tabs.now == Tab::Quick { self.error = Some(text) } else { self.tell(text, cx) }
        cx.notify();
    }
    pub fn flag(&self, key: &str) -> bool { self.set[key].as_bool().unwrap_or(true) }
    pub fn num(&self, key: &str, or: f64) -> f64 { self.set[key].as_f64().unwrap_or(or) }

    // ---- voices ---------------------------------------------------------------------------

    pub fn engines(&self) -> impl Iterator<Item = &Value> { self.cfg["engines"].as_array().into_iter().flatten().filter(|e| e["id"] != "gemini") }
    pub fn engine(&self) -> &Value {
        let id = self.voice.split(':').next().unwrap_or("");
        self.engines().find(|e| e["id"] == id).unwrap_or(&Value::Null)
    }
    fn hidden(&self, name: &str) -> bool { self.hide.contains(name) }
    /// A voice without a language list speaks all languages.
    fn speaks(v: &Value, lang: &str) -> bool { v["languages"].as_array().is_none_or(|l| l.is_empty() || l.iter().any(|x| x == lang)) }
    pub fn owns_server(&self) -> bool { crate::server::alive().is_some() }
    /// Also the Gemini voices. They are for long texts only.
    fn find_any(&self, name: &str) -> Option<&Value> { self.cfg["engines"].as_array().into_iter().flatten().flat_map(|e| e["voices"].as_array().into_iter().flatten()).find(|v| v["name"] == name) }
    pub fn find(&self, name: &str) -> Option<&Value> { self.engines().flat_map(|e| e["voices"].as_array().into_iter().flatten()).find(|v| v["name"] == name) }
    pub fn voice_label(&self, name: &str) -> String { self.find_any(name).map_or_else(|| name.to_string(), |v| self.label(v)) }
    fn label(&self, v: &Value) -> String {
        let (name, id) = (v["name"].as_str().unwrap_or(""), v["id"].as_str().unwrap_or(""));
        let gender = v["gender"].as_str().filter(|g| !g.is_empty() && *g != "unknown").map(|g| format!(" — {g}")).unwrap_or_default();
        format!("{}{gender}{}", v["label"].as_str().filter(|l| !l.is_empty()).unwrap_or(id), if self.hidden(name) { " (hidden)" } else { "" })
    }

    /// Fast text of a closed list that has many rows.
    pub fn quick_text(&self, which: Id) -> Option<String> { matches!(which, "voice" | "lvoice").then(|| self.voice_label(&self.value(which))) }
    pub fn options(&self, which: Id) -> Vec<Opt> {
        let plain = |first: &str, key: &str| {
            let list = self.engine()["capabilities"][key].as_array().cloned().unwrap_or_default();
            std::iter::once((Some(String::new()), first.to_string())).chain(list.iter().filter_map(|v| {
                let id = v.as_str().or(v["id"].as_str())?.to_string();
                let text = v["label"].as_str().map_or_else(|| title(&id), String::from);
                Some((Some(id), text))
            })).collect::<Vec<_>>()
        };
        match which {
            "lang" => LANGS.iter().map(|(v, t)| (Some(v.to_string()), t.to_string())).collect(),
            "expStyle" => plain("Normal", "styles"),
            "expPace" => plain("Normal pace", "paces"),
            "voice" | "lvoice" => {
                let (mut out, now) = (vec![], self.value(which));
                for e in self.cfg["engines"].as_array().into_iter().flatten().filter(|e| which == "lvoice" || e["id"] != "gemini") {
                    let all: Vec<&Value> = e["voices"].as_array().into_iter().flatten().collect();
                    let show: Vec<&&Value> = all.iter().filter(|v| { let n = v["name"].as_str().unwrap_or(""); n == now || !self.hidden(n) }).collect();
                    if show.is_empty() { continue }
                    out.push((None, e["label"].as_str().unwrap_or("").to_string()));
                    out.extend(show.iter().map(|v| (v["name"].as_str().map(String::from), self.label(v))));
                }
                if which == "voice" { out.extend(self.pack_rows()) }
                out
            }
            _ => self.row_options(which),
        }
    }
    pub fn value(&self, which: Id) -> String {
        match which { "lang" => self.lang.clone(), "voice" => self.voice.clone(), "expStyle" => self.style.clone(), "expPace" => self.pace.clone(), "lvoice" => Some(self.row_value(which)).filter(|v| !v.is_empty()).unwrap_or_else(|| self.voice.clone()), _ => self.row_value(which) }
    }
    pub fn choose(&mut self, which: Id, value: String, cx: &mut Context<Self>) {
        match which {
            "lang" => {
                self.lang = value.clone();
                self.badge = None;
                self.keep("lang", json!(value), cx);
                let before = self.voice.clone();
                self.voice_for(&value);
                if before != self.voice { self.keep("voice", json!(self.voice), cx) }
                self.detect_soon(cx);
            }
            "voice" => {
                self.voice = value.clone();
                self.keep("voice", json!(value), cx);
                self.remember(cx);
                self.fit_speed();
                if value.starts_with("google:") { self.call(cx, |api| api.get("/api/google-tts/usage").unwrap_or_default(), |w, u, cx| { w.usage = u; cx.notify() }) }
            }
            "expStyle" => { self.style = value.clone(); self.keep("expressive_style", json!(value), cx) }
            "expPace" => { self.pace = value.clone(); self.keep("expressive_pace", json!(value), cx) }
            _ => self.row_choose(which, value, cx),
        }
        cx.notify();
    }

    fn remember(&mut self, cx: &mut Context<Self>) {
        // During a read of two languages, this is the language of the sentence you hear.
        let now = self.read.as_ref().filter(|r| r.playing && self.lang == "auto").and_then(|r| r.list.get(r.idx)).map(|s| s.lang.clone()).filter(|l| !l.is_empty());
        let lang = now.unwrap_or_else(|| self.eff_lang.clone());
        if lang.is_empty() || lang == "auto" || !self.flag("auto_voice_switch") { return }
        let name = lang_name(&lang);
        if self.find(&self.voice).is_some_and(|v| Self::speaks(v, &lang)) {
            self.voices.insert(lang, json!(self.voice));
            self.hint = format!("Remembered as your {name} voice.");
        } else {
            self.voices.remove(&lang);
            self.hint = format!("Not remembered for {name} - this voice does not speak it.");
        }
        self.keep("voices", Value::Object(self.voices.clone()), cx);
    }

    /// Take the voice that belongs to a language (`applyVoiceForLang`).
    /// The voice, or the first voice of a custom voice that was deleted: the server still speaks with that one.
    pub fn known(&self, name: &str) -> Option<&Value> { self.find(name).or_else(|| name.find(['+', '~']).and_then(|i| self.find(&name[..i]))) }
    pub fn voice_for(&mut self, lang: &str) {
        if lang.is_empty() || lang == "auto" || !self.flag("auto_voice_switch") { return }
        self.eff_lang = lang.to_string();
        let name = lang_name(lang);
        let able = |n: &str| self.known(n).is_some_and(|v| Self::speaks(v, lang));
        let kept = self.voices.get(lang).and_then(Value::as_str).unwrap_or("").to_string();
        if able(&kept) && !self.hidden(&kept) {
            self.voice = kept;
            self.hint = format!("Your {name} voice.");
        } else if able(&self.voice) {
            self.hint = format!("Pick a voice to remember it for {name}.");
        } else {
            let own = self.voice.split(':').next().unwrap_or("").to_string();
            let names: Vec<String> = self.engines().flat_map(|e| e["voices"].as_array().into_iter().flatten()).filter(|v| Self::speaks(v, lang)).filter_map(|v| v["name"].as_str().map(String::from)).collect();
            let pick = |ok: &dyn Fn(&String) -> bool| names.iter().find(|n| ok(n) && n.starts_with(&format!("{own}:"))).or_else(|| names.iter().find(|n| ok(n))).cloned();
            match pick(&|n| !self.hidden(n)).or_else(|| pick(&|_| true)) {
                Some(v) => { self.voice = v; self.hint = format!("Switched — the last voice does not speak {name}. Pick one to remember it.") }
                None => self.hint = format!("No installed voice speaks {name}."),
            }
        }
        self.fit_speed();
    }

    // ---- speed ----------------------------------------------------------------------------

    pub fn speed_range(&self) -> (f64, f64) {
        let e = self.engine();
        let (lo, hi) = (e["speed_floor"].as_f64().unwrap_or(0.7).max(0.7), e["speed_cap"].as_f64().unwrap_or(3.).min(3.));
        (lo, hi.max(lo))
    }
    fn fit_speed(&mut self) { let (lo, hi) = self.speed_range(); self.speed = self.speed.clamp(lo, hi) }
    pub fn set_speed(&mut self, v: f64, cx: &mut Context<Self>) {
        let (lo, hi) = self.speed_range();
        let v = ((v / 0.05).round() * 0.05).clamp(lo, hi);
        let v = (v * 100.).round() / 100.;
        if v != self.speed { self.speed = v; self.keep("speed", json!(v), cx) }
    }
    // Sliders by name.
    pub fn range(&self, id: Id) -> (f64, f64, f64) { match id { "speed" => { let (lo, hi) = self.speed_range(); (lo, hi, 0.05) } _ => match crate::rows::find(id).map(|r| r.kind) { Some(crate::rows::Kind::Slide(a, b, c)) => (a, b, c), _ => (0., 1., 1.) } } }
    pub fn number(&self, id: Id) -> f64 { match id { "speed" => self.speed, _ => crate::rows::find(id).and_then(|r| self.get(r).as_f64()).unwrap_or(0.) } }
    pub fn set_number(&mut self, id: Id, v: f64, cx: &mut Context<Self>) {
        if id == "speed" { return self.set_speed(v, cx) }
        let (lo, hi, step) = self.range(id);
        let v = (((v / step).round() * step).clamp(lo, hi) * 100.).round() / 100.;
        if v != self.number(id) && let Some(r) = crate::rows::find(id) { self.put(r, if step.fract() == 0. { json!(v as i64) } else { json!(v) }, cx) }
    }

    // Text boxes by name.
    pub fn typed(&mut self, id: Id, text: String, _window: &mut Window, cx: &mut Context<Self>) {
        match id { "histSearch" => self.hist_search(cx), "setSearch" => cx.notify(), "voiceSearch" => self.voc_typed(text, cx), "pal" => self.pal_typed(cx), _ => {} }
    }
    pub fn entered(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        match id { "ask" => self.ask_done(true, window, cx), "link" => self.link_done(true, window, cx), "dAddWord" | "dAddRepl" => self.dict_add(window, cx), "dEditWord" | "dEditRepl" => self.dict_keep(cx), "mixLabel" => self.mix_save(cx), "localModelPath" => self.model_use(None, cx), _ => self.box_keep(id, cx) }
    }
    /// The user left a text box: a setting is saved now, not at each letter.
    pub fn left(&mut self, id: Id, cx: &mut Context<Self>) { if id != "localModelPath" { self.box_keep(id, cx) } }
    pub fn escaped(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "ask" => self.ask_done(false, window, cx),
            "link" => self.link_done(false, window, cx),
            "dEditWord" | "dEditRepl" => { self.dict_leave(cx); window.focus(&self.at_root, cx) }
            // Esc clears a search.
            _ if id.ends_with("Search") => { self.field_set(id, "", cx); self.typed(id, String::new(), window, cx) }
            _ => { if crate::rows::find(id).is_some() { let v = self.row_value(id); self.field_set(id, &v, cx) } window.focus(&self.at_root, cx) }
        }
    }

    /// Why the speed stops below 3x. Empty when ffmpeg works.
    pub fn speed_note(&self) -> String {
        let (lo, hi) = self.speed_range();
        if hi >= 3. || self.engine().is_null() { return String::new() }
        let head = if hi - lo < 0.01 { format!("Speed is fixed at {hi:.2}x for this voice on this PC.") } else { format!("Speed is capped at {hi:.2}x on this PC.") };
        let part = |k: &str| self.ffmpeg["ffmpeg"][k].as_str().unwrap_or("").to_string();
        [head, part("detail"), part("hint")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }
    /// Text of the ffmpeg button, and if it can be pressed.
    pub fn ffmpeg_offer(&self) -> Option<(String, bool)> {
        let f = &self.ffmpeg;
        if f["ffmpeg"]["available"].as_bool().unwrap_or(true) || !f["can_download"].as_bool().unwrap_or(false) { return None }
        Some(match f["install"]["state"].as_str().unwrap_or("idle") {
            "idle" | "done" => (format!("Download ffmpeg ({} MB)", f["download_mb"]), !f["models_busy"].as_bool().unwrap_or(false)),
            "error" | "failed" => ("Try again".into(), true),
            _ => (format!("Downloading... {:.0}%", f["install"]["fraction"].as_f64().unwrap_or(0.) * 100.), false),
        })
    }
    pub fn ffmpeg_go(&mut self, path: &'static str, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.post(path, &json!({})), |w, r, cx| {
            if let Err(e) = r { w.error = Some(e) }
            w.ffmpeg_watch(cx);
        });
    }
    fn ffmpeg_watch(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            let Ok(api) = this.read_with(cx, |w, _| w.api.clone()) else { break };
            let (f, cfg) = cx.background_executor().spawn(async move { (api.get("/api/ffmpeg").unwrap_or_default(), api.get("/api/config").ok()) }).await;
            let busy = !matches!(f["install"]["state"].as_str().unwrap_or("idle"), "idle" | "done" | "error" | "failed");
            this.update(cx, |w, cx| { w.ffmpeg = f; if let Some(c) = cfg { w.cfg = c } cx.notify() }).ok();
            if !busy { break }
            cx.background_executor().timer(Duration::from_millis(700)).await;
        }).detach();
    }

    /// "Google wavenet: 12 of 900000 free characters used this month (0 %). … left."
    pub fn google_line(&self) -> Option<String> {
        if !self.voice.starts_with("google:") { return None }
        let tier = [("-Chirp3-HD-", "chirp3-hd"), ("-Wavenet-", "wavenet"), ("-Neural2-", "neural2"), ("-Standard-", "standard")].iter().find(|(k, _)| self.voice.contains(k))?.1;
        let (used, limit) = (self.usage["tiers"][tier]["used"].as_u64()?, self.usage["tiers"][tier]["limit"].as_u64().filter(|l| *l > 0)?);
        Some(format!("Google {tier}: {} of {} free characters used this month ({} %). {} left.", thousands(used), thousands(limit), (used * 100 + limit / 2) / limit, thousands(limit.saturating_sub(used))))
    }

    // ---- language of the text -------------------------------------------------------------

    fn detect_soon(&mut self, cx: &mut Context<Self>) {
        if self.lang != "auto" { self.detect = None; return }
        self.detect = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |w, cx| {
                let text: String = doc::markdown(w.ed.read(cx)).0.chars().take(5000).collect();
                if text.is_empty() { w.badge = None; return cx.notify() }
                w.call(cx, move |api| api.post("/api/detect-lang", &json!({"text": text})).ok(), |w, r, cx| {
                    let Some(lang) = r.and_then(|r| r["detected_lang"].as_str().map(String::from)) else { return };
                    if w.lang != "auto" { return }
                    w.badge = Some(lang.clone());
                    // During a read each sentence picks its own voice, so a late answer must not switch it.
                    if !w.reading() { w.voice_for(&lang) }
                    cx.notify();
                });
            }).ok();
        }));
    }

    // ---- summary --------------------------------------------------------------------------

    pub fn summarize(&mut self, cut: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() { return }
        let mut text = doc::markdown(self.ed.read(cx)).0;
        (self.error, self.too_long) = (None, false);
        if text.is_empty() { self.error = Some("Type or paste some text first.".into()); return cx.notify() }
        let n = text.chars().count();
        if n > SUM_LIMIT {
            if !cut {
                self.error = Some(format!("Text is {n} characters - over the {SUM_LIMIT}-character summarize limit. Nothing was summarized."));
                self.too_long = true;
                return cx.notify();
            }
            text = text.chars().take(SUM_LIMIT).collect();
        }
        self.busy = Some("Summarizing…");
        let run = self.keys.run;
        let get = |k: &str| self.set[k].clone();
        let body = json!({"text": text, "lang": self.lang, "algorithm": get("summarize_algorithm"), "ratio": get("summarize_ratio"), "sentences": get("summarize_sentences"), "length_mode": get("summarize_length_mode")});
        let (prompt, prompt_id) = (get("nim_prompt"), get("prompt_active"));
        let (dirty, api) = (std::mem::take(&mut self.dirty), self.api.clone());
        self.save = None;
        cx.spawn_in(window, async move |this, cx| {
            // The server reads some summary settings from its own file, so they go first.
            let (first, body_of) = (api.clone(), Value::Object(dirty.clone()));
            if !dirty.is_empty() && let Err(e) = cx.background_executor().spawn(async move { first.post("/api/settings", &body_of) }).await {
                this.update(cx, |w, cx| w.unsaved(dirty, e, cx)).ok();
            }
            let done = cx.background_executor().spawn(async move {
                let r = api.post("/api/summarize", &body)?;
                if r["summary"].as_str().is_none_or(|s| s.trim().is_empty()) { return Err("the summary is empty".to_string()) }
                let mut h = json!({"origin": "web", "action": "summarize", "text": body["text"], "prompt": prompt, "prompt_id": prompt_id, "result_text": r["summary"], "algorithm": r["algorithm"].as_str().or(body["algorithm"].as_str()).unwrap_or("")});
                for k in ["model", "warning", "outcome"] { if !r[k].is_null() { h[k] = r[k].clone() } }
                api.post("/api/history", &h).ok();
                Ok::<_, String>(r)
            }).await;
            this.update_in(cx, |w, window, cx| {
                w.busy = None;
                match done {
                    Ok(r) => {
                        let summary = r["summary"].as_str().unwrap_or("").to_string();
                        w.error = r["warning"].as_str().filter(|s| !s.is_empty()).map(String::from);
                        w.ed.update(cx, |e, cx| doc::set_text(e, &summary, window, cx));
                        // The Stop key came while the summary was made: show it, but do not read it.
                        if w.keys.run == run { w.speak(false, cx) }
                        window.focus(&w.at_reader, cx);
                    }
                    Err(e) => w.error = Some(format!("Failed: {e}")),
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    // ---- link -----------------------------------------------------------------------------

    pub fn link_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = doc::active(self.ed.read(cx)).link.unwrap_or_default();
        let f = self.field("link", "https://", false, window, cx);
        f.update(cx, |f, cx| { f.set(if now.is_empty() { "https://" } else { &now }, cx) });
        window.focus(&f.read(cx).focus.clone(), cx);
        self.link = true;
        cx.notify();
    }
    pub fn link_done(&mut self, take: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.link) { return }
        if take {
            let url = self.field_text("link", cx).trim().to_string();
            let url = if url == "https://" { String::new() } else { url };
            if url.is_empty() || crate::md::is_web(&url) {
                self.ed.update(cx, |e, cx| doc::set_link(e, &url, window, cx));
            } else { self.error = Some("A link must start with http:// or https://.".into()) }
        }
        window.focus(&self.ed.read(cx).focus_handle(cx), cx);
        cx.notify();
    }
}

pub fn lang_name(code: &str) -> String {
    LANGS.iter().find(|l| l.0 == code).map_or_else(|| code.to_uppercase(), |l| l.1.to_string())
}
fn title(id: &str) -> String {
    let t = id.replace(['_', '-'], " ");
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(i, c)| (i > 0 && (s.len() - i) % 3 == 0).then_some(' ').into_iter().chain([c])).collect()
}
