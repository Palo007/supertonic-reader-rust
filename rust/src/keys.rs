//! What the hotkeys and the tray icon do. The keys come from the thread in desk.rs.
use crate::{clip::{self, Grab}, desk::{self, Event, Missing}, html, md, win::{SUM_LIMIT, Win}};
use gpui::*;
use serde_json::{Value, json};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

pub const ACTIONS: [&str; 4] = ["speak", "pause", "stop", "summarize"];
const RAW: &str = "Summary unavailable. Reading the original text.";
const FALLBACK: &str = "AI summary unavailable. A local summary is read instead.";
const SHORT: &str = "Text too short to summarize. Reading it in full.";
const LONG: &str = "The selected text exceeds summarization limits";

/// "ctrl+alt+s" -> (modifiers, key). None when it is not a key combination.
pub fn parse(text: &str) -> Option<(u32, u32)> {
    let (mut mods, mut key) = (0, None);
    for part in text.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()) {
        let num = |head: &str| part.strip_prefix(head).and_then(|n| n.parse::<u32>().ok());
        let k = match part.as_str() {
            "ctrl" | "control" => { mods |= MOD_CONTROL; continue }
            "alt" => { mods |= MOD_ALT; continue }
            "shift" => { mods |= MOD_SHIFT; continue }
            "win" | "windows" => { mods |= MOD_WIN; continue }
            "space" => 0x20, "enter" | "return" => 0x0D, "tab" => 0x09, "esc" | "escape" => 0x1B, "backspace" => 0x08, "insert" => 0x2D, "delete" => 0x2E,
            "home" => 0x24, "end" => 0x23, "pageup" => 0x21, "pagedown" => 0x22, "left" => 0x25, "up" => 0x26, "right" => 0x27, "down" => 0x28,
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => p.as_bytes()[0].to_ascii_uppercase() as u32,
            _ => match (num("f"), num("num")) { (Some(n @ 1..=24), _) => 0x6F + n, (_, Some(n @ 0..=9)) => 0x60 + n, _ => return None },
        };
        if key.replace(k).is_some() { return None }
    }
    key.filter(|_| mods != 0).map(|k| (mods, k))
}
/// "ctrl+alt+s" -> "Ctrl+Alt+S"
pub fn pretty(text: &str) -> String {
    text.split('+').map(str::trim).filter(|p| !p.is_empty()).map(|p| { let mut c = p.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect::<Vec<_>>().join("+")
}

/// One space between words, no spaces at the ends of a line, at most one empty line.
fn tidy(text: &str) -> String {
    let mut out: Vec<String> = vec![];
    for l in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let l = l.split([' ', '\t']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").trim().to_string();
        if !l.is_empty() || out.last().is_some_and(|l| !l.is_empty()) { out.push(l) }
    }
    out.join("\n").trim().to_string()
}

/// The same words in both texts? Marks such as `#` and `*` do not count.
fn same_words(a: &str, b: &str) -> bool {
    let words = |t: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
    words(a) == words(b)
}
/// The text with headings and list marks, when the clipboard shows them. The words stay the same.
fn markup(plain: &str, page: &str) -> String {
    fn no_links(v: &mut Value) {
        if let Some(m) = v.get_mut("marks").and_then(Value::as_array_mut) { m.retain(|m| m["type"] != "link") }
        if let Some(c) = v.get_mut("content").and_then(Value::as_array_mut) { c.iter_mut().for_each(no_links) }
    }
    let mut nodes = if page.contains('<') { html::to_nodes(page) } else { vec![] };
    nodes.iter_mut().for_each(no_links);
    let rich = md::from_doc(&json!({"type": "doc", "content": nodes})).0;
    if !rich.is_empty() && same_words(&rich, plain) { return rich }
    let look = layout(plain);
    if same_words(&look, plain) { look } else { plain.into() }
}
/// Plain text has no marks, but its shape says something: a bullet sign is a list, a short line alone is a heading.
fn layout(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let many = lines.iter().filter(|l| !l.is_empty()).count() > 1;
    let number = |l: &str| l.split_once(' ').and_then(|(n, rest)| { let d = n.strip_suffix(['.', ')'])?; ((1..=2).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{d}. {}", rest.trim())) });
    let bullet = |l: &str| l.split_once(' ').and_then(|(b, rest)| (b.chars().count() == 1 && "•‣◦⁃∙·▪●○−–—".contains(b)).then(|| format!("- {}", rest.trim())));
    lines.iter().enumerate().map(|(i, l)| {
        if let Some(l) = bullet(l).or_else(|| number(l)) { return l }
        let alone = (i == 0 || lines[i - 1].is_empty()) && lines.get(i + 1).is_none_or(|n| n.is_empty()) && lines[i + 1..].iter().any(|l| !l.is_empty());
        let head = many && alone && !l.is_empty() && l.split_whitespace().count() <= 10 && !l.ends_with(['.', '!', '?', ':', ';', ',', '…']) && !l.starts_with(['-', '*', '+', '#', '>', '•', '‣', '◦', '▪', '●', '○']);
        if head { format!("## {l}") } else { l.to_string() }
    }).collect::<Vec<_>>().join("\n")
}

/// The part of this window that belongs to the hotkeys.
#[derive(Default)]
pub struct Keys {
    /// The self-check sets this off, so a test does not take the keys of the user.
    pub off: bool,
    pub asked: Value,
    /// None: the keys are not asked for yet.
    pub missing: Option<Missing>,
    /// A hotkey works on a text, before the read starts. Stop makes the number new.
    pub run: u64,
    pub busy: bool,
    /// The next read is from a hotkey: it gets a card and goes to the browser.
    pub next: bool,
}

impl Win {
    pub fn on_desk(&mut self, e: Event, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Open => self.show(window),
            Event::Small => if self.habit("minimizeToTray") { self.hide() },
            Event::Quit => if self.may_close(window, cx) { self.close(); cx.quit() } else { self.show(window) },
            Event::Keys(m) => { self.keys.missing = Some(m); self.beat(cx); cx.notify() }
            Event::Key("speak") => self.key_read(None, cx),
            // A second press ends a summary that takes too long.
            Event::Key("summarize") => if self.keys.busy && self.busy == Some("Summarizing…") { self.key_stop(cx) } else { self.key_sum(cx) },
            Event::Key("pause") => if self.reading() || self.read.as_ref().is_some_and(|r| r.held()) { self.toggle(cx) },
            Event::Key(_) => self.key_stop(cx),
        }
    }

    // ---- tray -----------------------------------------------------------------------------

    /// The window sends its messages at once, so both work through the queue: in the middle of a GPUI call that is too early.
    pub fn show(&self, window: &Window) {
        let h = crate::frame::own_window() as _;
        unsafe { ShowWindowAsync(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW }) };
        window.activate_window();
    }
    pub fn hide(&self) { unsafe { ShowWindowAsync(crate::frame::own_window() as _, SW_HIDE) }; }
    /// A tray setting. The last known value also works before the server answers.
    pub fn habit(&self, id: crate::win::Id) -> bool { if self.set.is_null() { self.local.get(id).is_some_and(|v| v == true) } else { self.on(id) } }
    /// After the settings are new: the keys, and the tray settings for the next start.
    pub fn keys_fit(&mut self, cx: &mut Context<Self>) {
        for id in ["minimizeToTray", "closeToTray", "startToTray"] { if self.local.get(id).is_some_and(|v| v == true) != self.on(id) { self.keep_local(id, json!(self.on(id)), cx) } }
        if self.keys.off || self.keys.asked == self.set["hotkeys"] { return }
        self.keys.asked = self.set["hotkeys"].clone();
        desk::set_keys(ACTIONS.map(|a| (a, self.key_text(a))).to_vec());
    }
    pub fn key_text(&self, action: &str) -> String { let id = match action { "speak" => "hkSpeak", "pause" => "hkPause", "stop" => "hkStop", _ => "hkSummarize" }; self.row_value(id) }
    /// Tell the server that the keys work, so other pages can show it.
    pub fn beat(&self, cx: &mut Context<Self>) {
        let missing = self.keys.missing.clone();
        let keys: serde_json::Map<_, _> = ACTIONS.iter().map(|a| (a.to_string(), json!(pretty(&self.key_text(a))))).collect();
        let body = json!({"pid": std::process::id(), "interval": 10, "hotkeys": keys, "missing": missing});
        let (known, port) = (missing.is_some(), self.port);
        self.call(cx, move |api| {
            let cfg = api.get(crate::api::WHO)?;
            // The old app stops our server and takes the port.
            if crate::server::foreign(port, cfg["root"].as_str().unwrap_or("")) { return Err(crate::api::AWAY.to_string()) }
            if known { api.post("/api/hotkeys/alive", &body)?; }
            Ok(cfg["download"].clone())
        }, |w, r, cx| match r {
            Ok(now) => if w.cfg["download"] != now && w.cfg.is_object() { w.cfg["download"] = now; cx.notify() },
            Err(e) => if e.starts_with(crate::api::AWAY) { w.gone(cx) },
        });
    }

    // ---- reads ----------------------------------------------------------------------------

    fn key_stop(&mut self, cx: &mut Context<Self>) {
        self.keys.run += 1;
        // Do not wait for the server: the next key must work at once.
        if std::mem::take(&mut self.keys.busy) || self.busy == Some("Splitting…") { self.busy = None }
        self.dropped = self.runs;
        self.stop(cx);
    }
    /// A key does nothing while the last one still works. False: not now.
    fn key_go(&mut self, what: &'static str, cx: &mut Context<Self>) -> bool {
        if self.keys.busy { return false }
        if self.busy.is_some() { desk::bubble("Supertonic still works on the last text. Try again in a moment."); return false }
        if self.offline.is_some() { desk::bubble("The speech server is not ready. Try again in a moment."); return false }
        self.keys.run += 1;
        (self.keys.busy, self.busy) = (true, Some(what));
        cx.notify();
        true
    }
    /// The work of a key is done, or Stop came: then the text is not read.
    fn key_end(&mut self, run: u64) -> bool {
        if run != self.keys.run { return false }
        (self.keys.busy, self.busy) = (false, None);
        true
    }

    /// Read the marked text, or a text that the browser sent.
    pub fn key_read(&mut self, given: Option<Grab>, cx: &mut Context<Self>) {
        if !self.key_go("Copying…", cx) { return }
        let run = self.keys.run;
        self.call(cx, move |api| (given.unwrap_or_else(clip::grab), api.get("/api/settings")), move |w, (g, set), cx| {
            if !w.key_end(run) { return }
            if let Ok(set) = set { w.take_settings(set, cx) }
            let log = json!({"origin": "key", "action": "speak", "algorithm": w.set["summarize_algorithm"].as_str().unwrap_or(""), "text": g.text});
            w.key_say(&g.text, &g.html, log, cx);
        });
    }

    fn key_sum(&mut self, cx: &mut Context<Self>) {
        if !self.key_go("Summarizing…", cx) { return }
        let run = self.keys.run;
        self.call(cx, move |api| {
            let g = clip::grab();
            let set = api.get("/api/settings");
            let done = if g.text.trim().is_empty() { None } else if g.text.chars().count() > SUM_LIMIT { Some((LONG.to_string(), Value::Null)) } else {
                let get = |k: &str| set.as_ref().map(|s| s[k].clone()).unwrap_or_default();
                let body = json!({"text": g.text, "lang": get("lang"), "algorithm": get("summarize_algorithm"), "ratio": get("summarize_ratio"), "sentences": get("summarize_sentences"), "length_mode": get("summarize_length_mode")});
                Some(summary(&g.text, &get("summarize_algorithm"), api.post("/api/summarize", &body)))
            };
            // The user wanted a summary, not a copy.
            if let Some(old) = g.before.filter(|old| !old.is_empty() && *old != g.text) && clip::read_text() == g.text { clip::set_text(&old) }
            (done, set)
        }, move |w, (done, set), cx| {
            if !w.key_end(run) { return }
            if let Ok(set) = set { w.take_settings(set, cx) }
            if let Some((say, log)) = done { w.key_say(&say, "", log, cx) }
            cx.notify();
        });
    }

    fn key_say(&mut self, text: &str, page: &str, log: Value, cx: &mut Context<Self>) {
        let most = (self.num("max_chars", 5000.) as usize).clamp(1, 5000);
        let (text, page) = (text.to_string(), page.to_string());
        let rich = self.flag("overlay_rich") && self.flag("preprocess_enabled");
        let run = self.keys.run;
        let fixed = self.lang.clone();
        self.keys.busy = true;
        self.busy = Some("Splitting…");
        // A copy can be very large, so the text work is not in the window thread.
        self.call(cx, move |api| {
            let text: String = tidy(&text).chars().take(most).collect();
            if text.is_empty() { return None }
            let say = if rich { markup(&text, &page) } else { text.clone() };
            let lang = if fixed != "auto" { fixed } else { api.post("/api/detect-lang", &json!({"text": text})).ok().and_then(|r| r["detected_lang"].as_str().map(String::from)).unwrap_or("en".into()) };
            Some((say, lang))
        }, move |w, got, cx| {
            if !w.key_end(run) { return }
            let Some((say, lang)) = got else { cx.notify(); return desk::bubble("There is no text to read.") };
            w.voice_for(&lang);
            w.keys.next = true;
            w.read_text(say, false, Some(log).filter(|l| !l.is_null()), lang, Some("From a hotkey".into()), cx);
        });
    }
}

/// What to say, and the entry for the history.
fn summary(text: &str, algorithm: &Value, got: Result<Value, String>) -> (String, Value) {
    let name = algorithm.as_str().unwrap_or("");
    let r = got.and_then(|r| if r["summary"].as_str().unwrap_or("").trim().is_empty() { Err("the summary is empty".to_string()) } else { Ok(r) })
        .unwrap_or_else(|e| json!({"summary": text, "outcome": "raw", "warning": format!("{name} failed, read the original instead: {e}").chars().take(2000).collect::<String>()}));
    let sum = r["summary"].as_str().unwrap_or("");
    let note = if r["outcome"] == "raw" { RAW } else if r["warning"].as_str().is_some_and(|w| !w.is_empty()) { FALLBACK } else if sum.trim() == text.trim() { SHORT } else { "" };
    let mut log = json!({"origin": "key", "action": "summarize", "algorithm": r["algorithm"].as_str().unwrap_or(name), "text": text, "summary": sum});
    for k in ["model", "warning", "outcome"] { if !r[k].is_null() { log[k] = r[k].clone() } }
    (format!("{note} {sum}").trim().to_string(), log)
}

#[cfg(test)]
mod tests {
    // Not super::*: gpui has its own #[test].
    use super::{FALLBACK, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, RAW, SHORT, json, markup, parse, pretty, summary, tidy};
    #[test]
    fn keys_like_the_old_program() {
        assert_eq!(parse("ctrl+alt+s"), Some((MOD_CONTROL | MOD_ALT, 'S' as u32)));
        assert_eq!(parse(" Win + Shift + F12 "), Some((MOD_WIN | MOD_SHIFT, 0x7B)));
        assert_eq!(parse("alt+num5"), Some((MOD_ALT, 0x65)));
        for bad in ["", "s", "ctrl", "ctrl+a+b", "ctrl+f25", "ctrl+č", "ctrl+foo"] { assert_eq!(parse(bad), None, "{bad}") }
        assert_eq!(pretty("ctrl + alt+pageup"), "Ctrl+Alt+Pageup");
    }
    /// The answers of parse_hotkey in the old hotkey reader. Only "ctrl+č" is new: Windows has no such key.
    #[test]
    fn same_answers_as_python() {
        let table: &[(&str, Option<(u32, u32)>)] = &[
            ("ctrl+alt+s", Some((3, 0x53))), ("Ctrl + Alt + P", Some((3, 0x50))), ("control+shift+F5", Some((6, 0x74))), ("win+space", Some((8, 0x20))), ("windows+a", Some((8, 0x41))), ("alt+enter", Some((1, 0xd))),
            ("alt+return", Some((1, 0xd))), ("ctrl+tab", Some((2, 0x9))), ("ctrl+esc", Some((2, 0x1b))), ("ctrl+escape", Some((2, 0x1b))), ("alt+backspace", Some((1, 0x8))), ("alt+insert", Some((1, 0x2d))),
            ("alt+delete", Some((1, 0x2e))), ("alt+home", Some((1, 0x24))), ("alt+end", Some((1, 0x23))), ("alt+pageup", Some((1, 0x21))), ("alt+pagedown", Some((1, 0x22))), ("alt+left", Some((1, 0x25))),
            ("alt+up", Some((1, 0x26))), ("alt+right", Some((1, 0x27))), ("alt+down", Some((1, 0x28))), ("ctrl+f1", Some((2, 0x70))), ("ctrl+f12", Some((2, 0x7b))), ("ctrl+f24", Some((2, 0x87))),
            ("ctrl+f25", None), ("ctrl+f0", None), ("alt+num0", Some((1, 0x60))), ("alt+num9", Some((1, 0x69))), ("alt+num10", None), ("s", None),
            ("ctrl", None), ("ctrl+alt", None), ("ctrl+a+b", None), ("ctrl+foo", None), ("", None), ("ctrl++", None),
            ("ctrl+7", Some((2, 0x37))), ("ctrl+-", None), ("+ctrl+a", Some((2, 0x41))), ("f5", None), ("alt+shift+ctrl+win+z", Some((15, 0x5a))), ("ctrl+ctrl+a", Some((2, 0x41))),
            ("ctrl+č", None)];
        for (text, want) in table { assert_eq!(parse(text), *want, "{text}") }
    }
    #[test]
    fn text_is_tidy_and_keeps_its_words() {
        assert_eq!(tidy("  a \t b \r\n\r\n\r\n\r\nc  \r"), "a b\n\nc");
        let plain = "Nadpis článku\n\n• prvý bod\n2) druhý\n\nKoniec vety.";
        assert_eq!(markup(plain, ""), "## Nadpis článku\n\n- prvý bod\n2. druhý\n\nKoniec vety.");
        assert_eq!(markup("Pozri web a dom.", "<p>Pozri <a href=\"https://a.b/c\">web</a> a <b>dom</b>.</p>"), "Pozri web a **dom**.");
        // Other words in the HTML: the plain text wins.
        assert_eq!(markup("Ahoj svet.", "<p>Ahoj.</p>"), "Ahoj svet.");
    }
    #[test]
    fn a_summary_says_what_went_wrong() {
        let a = json!("lsa");
        assert_eq!(summary("Text.", &a, Err("no".into())).0, format!("{RAW} Text."));
        assert_eq!(summary("Text.", &a, Ok(json!({"summary": "Text."}))).0, format!("{SHORT} Text."));
        assert_eq!(summary("Dlhý text.", &a, Ok(json!({"summary": "Text.", "warning": "w", "algorithm": "lsa"}))).0, format!("{FALLBACK} Text."));
        let (say, log) = summary("Dlhý text.", &a, Ok(json!({"summary": "Text.", "warning": "", "algorithm": "local"})));
        assert_eq!((say.as_str(), log["algorithm"].as_str(), log["origin"].as_str()), ("Text.", Some("local"), Some("key")));
    }
}
