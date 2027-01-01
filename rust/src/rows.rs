//! The list of all settings: one row for each, the same groups, names and hints as SET_GROUPS in static/index.html.
//! The lists, sliders and check boxes of all tabs read and write their values here, by name.
use crate::{parts::Opt, win::{Id, LANGS, Win}};
use gpui::Context;
use serde_json::{Value, json};

type Pairs = &'static [(&'static str, &'static str)];
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Check,
    /// Fixed values. An empty list means that `Win::options` makes the values.
    List(Pairs),
    Slide(f64, f64, f64),
    Text,
    /// Hidden text: a key.
    Key,
    /// Many lines.
    Lines,
    /// The order of the summarizers.
    Chain,
}
pub struct Row {
    pub id: Id,
    /// Name of the value in /api/settings. Empty = the value belongs to this window (window.json).
    pub key: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub kind: Kind,
    pub unit: &'static str,
    /// `x`, `!x`, `x=a|b`: the row works only when this is true.
    pub dep: &'static str,
    /// Start value as JSON, for a row that the server does not know.
    pub def: &'static str,
    /// More words for the search.
    pub more: &'static str,
}
const fn row(id: Id, key: &'static str, name: &'static str, hint: &'static str, kind: Kind) -> Row { Row { id, key, name, hint, kind, unit: "", dep: "", def: "", more: "" } }
impl Row {
    const fn unit(mut self, s: &'static str) -> Self { self.unit = s; self }
    const fn dep(mut self, s: &'static str) -> Self { self.dep = s; self }
    const fn def(mut self, s: &'static str) -> Self { self.def = s; self }
    const fn more(mut self, s: &'static str) -> Self { self.more = s; self }
}

pub const SUMMARIZERS: Pairs = &[("lsa", "centroid (free default)"), ("lex-rank", "lex-rank"), ("text-rank", "text-rank"), ("luhn", "luhn"), ("edmundson", "edmundson"), ("sum-basic", "sum-basic"), ("kl", "kl"), ("reduction", "reduction"),
    ("nim", "AI (NVIDIA NIM)"), ("google", "AI (Google Gemini)"), ("openrouter", "AI (OpenRouter)"), ("local", "AI (offline, on this PC)"), ("chain", "Ordered fallback (first that works)")];
const NET: &str = "sumAlgo=nim|google|openrouter|chain";
const AI: &str = "sumAlgo=nim|google|openrouter|local|chain";
use Kind::*;

pub struct Group { pub name: &'static str, pub rows: &'static [Row] }
pub static GROUPS: &[Group] = &[
    Group { name: "Profiles", rows: &[
        row("profile", "", "Profile", "A saved set of every setting. Choosing one applies the whole set.", List(&[])),
    ] },
    Group { name: "Reading", rows: &[
        row("lang", "lang", "Language", "Auto detects from the text.", List(&[])),
        row("voice", "voice", "Voice", "Engine and voice, or a saved mix.", List(&[])),
        row("speed", "speed", "Speed", "How fast the text is read.", Slide(0.7, 3., 0.05)).unit("×"),
        row("steps", "total_steps", "Quality", "More steps: slower, cleaner.", Slide(2., 12., 1.)),
        row("gap", "gap", "Sentence gap", "Silence between sentences.", Slide(0.05, 1., 0.05)).unit(" s"),
        row("autoVoiceSwitch", "auto_voice_switch", "Auto-switch voice by language", "Remembers one voice per language.", Check),
    ] },
    Group { name: "Ease into fast speech", rows: &[
        row("rampEnabled", "ramp_enabled", "Ease in at the start of a read", "Opens slower, then reaches your speed.", Check),
        row("rampThreshold", "ramp_threshold", "Ease in above", "Also the speed it opens at.", Slide(1., 3., 0.05)).unit("×").dep("rampEnabled"),
        row("rampSeconds", "ramp_seconds", "Ease-in length", "Counted in seconds actually heard, not wall clock.", Slide(1., 30., 0.5)).unit(" s").dep("rampEnabled"),
    ] },
    Group { name: "Word highlight", rows: &[
        row("wordHighlightEnabled", "word_highlight", "Light each word as it is read", "Off means no word cursor anywhere, in either mode.", Check),
        row("wordTimingAccurate", "word_timing_accurate", "Accurate word timing", "Downloads an aligner model and costs CPU.", Check).dep("wordHighlightEnabled"),
    ] },
    Group { name: "Reading card (hotkey)", rows: &[
        row("overlayEnabled", "overlay_enabled", "Show a card over other windows", "It shows the words of a hotkey read, over all programs.", Check),
        row("overlaySkipInPage", "overlay_skip_when_page_highlights", "Hide the card when a browser page is highlighting", "Only takes effect while a browser extension is following the read; the card still opens when the page cannot be highlighted, such as a PDF.", Check).dep("overlayEnabled"),
        row("overlayRich", "overlay_rich", "Draw the card as rich text", "Headings and bullets instead of raw marks.", Check).dep("overlayEnabled"),
        row("overlayRows", "overlay_rows", "Card height", "1 to 20 rows of text.", Slide(1., 20., 1.)).unit(" rows").dep("overlayEnabled"),
        row("overlayFontSize", "overlay_font_size", "Card text size", "9 to 28 points.", Slide(9., 28., 1.)).unit(" pt").dep("overlayEnabled"),
        row("overlayWidth", "overlay_width", "Card width", "400 to 1600 pixels. The preview below shows the shape of the card.", Slide(400., 1600., 20.)).unit(" px").dep("overlayEnabled"),
    ] },
    Group { name: "Desktop window (tray)", rows: &[
        row("minimizeToTray", "minimize_to_tray", "Minimize to tray", "The window goes to the icon near the clock, not to the taskbar.", Check),
        row("closeToTray", "close_to_tray", "Close (X) to tray", "The X hides the window, and the hotkeys go on. Right click the tray icon and pick Quit to end the program.", Check),
        row("startToTray", "start_to_tray", "Start into the system tray", "The program starts hidden. Click the tray icon to open the window.", Check),
    ] },
    Group { name: "Text handling", rows: &[
        row("preprocessEnabled", "preprocess_enabled", "Clean markdown and code", "Drops marks the voice cannot say, and citations.", Check),
        row("normalizeEnabled", "normalize_enabled", "Read numbers, dates, abbreviations", "Turns 4. 9. 2026 into words.", Check),
        row("dictOn", "", "Fix pronunciation before speaking", "Uses your Dictionary list.", Check).def("true"),
        row("dLang", "", "Dictionary language", "Which word list the Dictionary tab shows.", List(&[])).def("\"sk\""),
    ] },
    Group { name: "Summarize", rows: &[
        row("sumAlgo", "summarize_algorithm", "Summarizer", "Local maths, or an AI provider.", List(SUMMARIZERS)),
        row("sumLength", "summarize_length_mode", "Length", "Fixed sentences, or a percent of the text. 10 sentences at 20 % gives 2.", List(&[("fixed", "Fixed sentences"), ("percent", "Percent of the text")])),
        row("sumSentences", "summarize_sentences", "Sentences", "The real length control. A word budget does not work.", Slide(1., 10., 1.)).dep("sumLength=fixed"),
        row("sumRatio", "summarize_ratio", "Ratio", "Percent mode: the share of the text's sentences, for every summarizer. Fixed mode: only the maths summarizers.", Slide(0.05, 0.5, 0.05)).unit("%"),
        row("sumRetries", "summarize_retries", "Retries", "Tries again after a rate limit or a dropped connection. 0 never retries.", Slide(0., 5., 1.)).dep(NET),
        row("sumRetryDelay", "summarize_retry_delay", "Retry delay", "Seconds before the first retry, then it backs off.", Slide(0.1, 30., 0.1)).unit(" s").dep(NET),
        row("tplPick", "prompt_active", "Prompt template", "Picking one activates it. Typing into the built-in forks a copy.", List(&[])).dep(AI),
        row("nimPrompt", "nim_prompt", "Prompt text", "It must contain a task line, or the model just tidies the text and hands it back.", Lines).dep(AI),
    ] },
    Group { name: "AI providers", rows: &[
        row("chain", "summarize_chain", "Summarizer order", "Tried top to bottom; the first that answers wins. Changing it switches the Summarizer to Ordered fallback.", Chain).dep("sumAlgo=chain"),
        row("nimKey", "nim_api_key", "NVIDIA NIM key", "Stored on this machine only.", Key).dep("sumAlgo=nim|chain"),
        row("nimModel", "nim_model", "NIM model", "", List(&[])).dep("sumAlgo=nim|chain"),
        row("googleKey", "google_api_key", "Gemini API key (Summary and Gemini voices)", "One key for two things: the Google Gemini summary and the free Gemini voices in Long text. Get it at aistudio.google.com. Stored on this machine only.", Key),
        row("gemExtraKeys", "gemini_tts_extra_keys", "More Gemini keys (voices only)", "Separate keys with commas. When one key's free requests are used up for the day, Long text continues with the next key. Google counts the free limit per Cloud project, so a key adds requests only when it comes from a different project. Stored on this machine only.", Key),
        row("googleModel", "google_model", "Google model", "", List(&[])).dep("sumAlgo=google|chain"),
        row("gttsKey", "gcloud_tts_api_key", "Google Cloud TTS key", "Stored on this machine only. Not the Gemini API key: this one needs a Cloud project with billing.", Key),
        row("gttsLangs", "gcloud_tts_langs", "Google voice languages", "Codes with commas, such as sk, en.", Text).more("usage limit limits quota free characters month chirp wavenet neural2 standard"),
        row("gttsProject", "gcloud_tts_project", "Google Cloud project", "The project of the key, for example tts-free-123456. Only the two Google links use it; with no project, Google opens the last project you used.", Text),
        row("openrouterKey", "openrouter_api_key", "OpenRouter key", "Stored on this machine only.", Key).dep("sumAlgo=openrouter|chain"),
        row("openrouterModel", "openrouter_model", "OpenRouter model", "", List(&[])).dep("sumAlgo=openrouter|chain"),
        row("localModelPath", "local_model_path", "Local model file", "A GGUF on this machine. Empty uses the downloaded copy.", Text).more("offline model gguf llama").dep("sumAlgo=local|chain"),
    ] },
    Group { name: "Hotkeys", rows: &[
        row("hkSpeak", "hotkeys.speak", "Read the marked text", "With nothing marked, it reads the clipboard. A new key works at once.", Text),
        row("hkPause", "hotkeys.pause", "Pause and resume", "It works only for a read that is on.", Text),
        row("hkStop", "hotkeys.stop", "Stop", "It also stops a summary that is not ready yet.", Text),
        row("hkSummarize", "hotkeys.summarize", "Summarize and read", "The marked text, or the clipboard. Your old clipboard text comes back.", Text),
    ] },
    Group { name: "History and view", rows: &[
        row("theme", "", "Theme", "", List(&[("dark", "Dark"), ("light", "Light")])).def("\"dark\""),
        row("glass", "", "Glass window", "The window lets a little of what is behind it shine through, like frosted glass.", Check).def("true"),
        row("histRich", "", "Rich text in history cards", "", Check).def("true"),
        row("histOrigin", "", "History origin filter", "", List(&[("", "All origins"), ("key", "Hotkey"), ("web", "Web")])).def("\"\""),
        row("histDays", "", "Delete history older than", "", List(&[("7", "7 days"), ("30", "30 days"), ("90", "90 days"), ("180", "6 months"), ("365", "1 year")])).def("\"30\""),
        row("listenDays", "", "Listening chart range", "", List(&[("7", "Last 7 days"), ("30", "Last 30 days"), ("90", "Last 90 days"), ("365", "Last year"), ("3650", "All time")])).def("\"90\""),
    ] },
    Group { name: "Long text jobs", rows: &[
        row("jobInherit", "", "Use my reading settings", "Off lets a job pick its own language, voice, speed and quality.", Check).def("true"),
        row("llang", "", "Job language", "", List(&[])).def("\"auto\"").dep("!jobInherit"),
        row("lvoice", "", "Job voice", "", List(&[])).def("\"\"").dep("!jobInherit"),
        row("lspeed", "", "Job speed", "", Slide(0.7, 3., 0.05)).unit("×").def("1.0").dep("!jobInherit"),
        row("lsteps", "", "Job quality", "", Slide(2., 12., 1.)).def("4").dep("!jobInherit"),
    ] },
];
pub fn group_of(id: Id) -> &'static str { GROUPS.iter().find(|g| g.rows.iter().any(|r| r.id == id)).map_or("", |g| g.name) }
pub fn all() -> impl Iterator<Item = &'static Row> { GROUPS.iter().flat_map(|g| g.rows) }
/// Settings that are not on the Settings page, because they are where they are used.
const ELSEWHERE: &[Row] = &[
    row("gemTtsModel", "gemini_tts_model", "Gemini model", "", List(&[("gemini-3.8-flash-lite-tts", "3.8 Flash Lite (cheaper)"), ("gemini-3.8-flash-tts", "3.8 Flash (best)")])),
    row("gemTtsFallback", "gemini_tts_fallback", "Go on with the other Gemini model", "", Check),
    row("gemTtsStyle", "gemini_tts_style", "How Gemini reads", "", Lines),
    row("vEngine", "", "Engine", "", List(&[])).def("\"\""),
    row("vShow", "", "Show", "", List(&[("installed", "Installed"), ("notInstalled", "Not installed"), ("all", "All, also not installed")])).def("\"installed\""),
    row("vSort", "", "Sort", "", List(&[("recent", "Last used"), ("name", "Name"), ("lang", "Language")])).def("\"recent\""),
    row("mixEngine", "", "Engine", "", List(&[])).def("\"\""),
    row("mixA", "", "Voice A", "", List(&[])).def("\"\""),
    row("mixB", "", "Voice B", "", List(&[])).def("\"\""),
    row("mixRatio", "", "Mix", "", Slide(0., 100., 5.)).def("50"),
    row("mixPitch", "", "Pitch", "", Slide(-6., 6., 0.5)).def("0"),
];
pub fn find(id: &str) -> Option<&'static Row> { all().chain(ELSEWHERE).find(|r| r.id == id) }

/// "a, b , c" -> ["a","b","c"]
pub fn parts(s: &str) -> Vec<String> { s.split(',').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect() }
pub fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) { (Some(a), Some(b)) => (a - b).abs() < 1e-9, _ => a == b || (a.is_null() && b == "") || (b.is_null() && a == "") }
}
pub fn number_text(v: f64, r: &Row) -> String {
    match (r.kind, r.unit) {
        (_, "%") => format!("{:.0}%", v * 100.),
        (Slide(_, _, s), u) => format!("{v:.*}{u}", if s >= 1. { 0 } else if s >= 0.1 { 1 } else { 2 }),
        (_, u) => format!("{v}{u}"),
    }
}

impl Win {
    pub fn get(&self, r: &Row) -> Value {
        match r.id {
            "lang" => return json!(self.lang), "voice" => return json!(self.voice), "speed" => return json!(self.speed),
            "theme" => return json!(if self.dark { "dark" } else { "light" }),
            "dictOn" => return json!(self.dict.on()),
            "nimPrompt" => return json!(self.prompt_text()),
            "profile" => return json!(self.profile_now().unwrap_or_default()),
            "mixEngine" | "mixA" | "mixB" => return json!(self.mix_value(r.id)),
            _ => {}
        }
        if r.key.is_empty() { return self.local.get(r.id).cloned().unwrap_or_else(|| self.def(r)) }
        let v = match r.key.split_once('.') { Some((a, b)) => &self.set[a][b], None => &self.set[r.key] };
        if v.is_null() { self.def(r) } else { v.clone() }
    }
    pub fn def(&self, r: &Row) -> Value {
        if !r.def.is_empty() { return serde_json::from_str(r.def).unwrap() }
        let d = &self.cfg["setting_defaults"];
        match r.key.split_once('.') { Some((a, b)) => d[a][b].clone(), None if r.id == "voice" => json!(format!("supertonic:{}", d["voice"].as_str().unwrap_or("F1"))), None => d[r.key].clone() }
    }
    /// The setting is not at its start value.
    pub fn changed(&self, r: &Row) -> bool {
        let d = self.def(r);
        // The server gives no start value for a key combination, and a profile is no value. The prompt text belongs to its template.
        !matches!(r.id, "profile" | "nimPrompt") && !d.is_null() && !same(&self.get(r), &d)
    }
    pub fn on(&self, id: Id) -> bool { find(id).is_some_and(|r| self.get(r).as_bool().unwrap_or(false)) }
    pub fn put(&mut self, r: &'static Row, v: Value, cx: &mut Context<Self>) {
        // The server refuses a longer text, together with all that is saved at the same time.
        let most = match r.id { "gemTtsStyle" => 2000, "nimPrompt" => 4000, _ => usize::MAX };
        if v.as_str().is_some_and(|t| t.chars().count() > most) { return self.tell(format!("Not saved: “{}” can have {most} characters at most.", r.name), cx) }
        self.touch(r, cx);
        match r.id {
            "theme" => return self.set_dark(v == "dark", cx),
            "dictOn" => return self.dict_on(v == true, cx),
            "lang" | "voice" => return self.choose(r.id, v.as_str().unwrap_or("").into(), cx),
            "speed" => return self.set_speed(v.as_f64().unwrap_or(1.), cx),
            "profile" => return self.profile_go(v.as_str().unwrap_or("").into(), cx),
            "nimPrompt" => return self.prompt_typed(v.as_str().unwrap_or(""), cx),
            "localModelPath" => return self.model_use(v.as_str().map(String::from), cx),
            _ => {}
        }
        match r.key.split_once('.') {
            _ if r.key.is_empty() => self.keep_local(r.id, v, cx),
            Some((a, b)) => { let mut o = self.set[a].clone(); o[b] = v; self.keep(a, o, cx) }
            None => self.keep(r.key, v, cx),
        }
        self.after(r.id, cx);
    }
    /// Work that belongs to a new value.
    fn after(&mut self, id: Id, cx: &mut Context<Self>) {
        match id {
            "histOrigin" => self.hist_load(cx),
            "listenDays" => self.stats_load(cx),
            "vEngine" | "vShow" | "vSort" => self.voc_top(cx),
            "jobInherit" | "lvoice" => self.long_voice(cx),
            // The box of the prompt text shows the other template now.
            "tplPick" => { self.areas.remove("nimPrompt"); }
            _ => {}
        }
    }
    /// Why a row does not work now: "only when Length is Fixed sentences".
    pub fn dead(&self, r: &Row) -> Option<String> {
        if r.dep.is_empty() { return None }
        let not = r.dep.starts_with('!');
        let (id, values) = r.dep.trim_start_matches('!').split_once('=').map_or((r.dep.trim_start_matches('!'), None), |(a, b)| (a, Some(b)));
        let parent = find(id)?;
        let now = self.get(parent);
        let on = match values { Some(v) => v.split('|').any(|v| now == v), None => now == true } != not;
        if on { return None }
        Some(match values {
            Some(v) if v.split('|').count() > 2 => format!("not used while {} is {}", parent.name, self.value_text(parent.id)),
            Some(v) => {
                let text = |v: &str| match parent.kind { List(l) => l.iter().find(|o| o.0 == v).map_or(v, |o| o.1).to_string(), _ => v.to_string() };
                format!("only when {} is {}", parent.name, v.split('|').map(text).collect::<Vec<_>>().join(" or "))
            }
            None if not => format!("off while {} is on", parent.name),
            None => format!("off — {}", parent.name),
        })
    }

    // Lists.
    pub fn row_options(&self, id: Id) -> Vec<Opt> {
        match (id, find(id).map(|r| r.kind)) {
            ("dLang", _) => self.cfg["languages"].as_array().into_iter().flatten().filter(|l| l["code"] != "auto").map(|l| { let c = l["code"].as_str().unwrap_or(""); (Some(c.to_string()), format!("{} ({c})", l["name"].as_str().unwrap_or(c))) }).collect(),
            ("tplPick", _) => std::iter::once((Some(String::new()), "Built-in (default)".to_string())).chain(self.templates().iter().map(|p| (p["id"].as_str().map(String::from), p["name"].as_str().unwrap_or("").to_string()))).collect(),
            ("profile", _) => self.profile_list(),
            ("vEngine" | "mixEngine" | "mixA" | "mixB", _) => crate::tabs::voices::choices(self, id),
            ("nimModel" | "googleModel" | "openrouterModel", _) => self.model_list(id),
            ("llang", _) => LANGS.iter().map(|(v, t)| (Some(v.to_string()), t.to_string())).collect(),
            (_, Some(List(l))) => l.iter().map(|(v, t)| (Some(v.to_string()), t.to_string())).collect(),
            _ => vec![],
        }
    }
    pub fn row_value(&self, id: Id) -> String {
        match find(id).map(|r| self.get(r)) { Some(Value::String(s)) => s, Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "), Some(v) if !v.is_null() => v.to_string(), _ => String::new() }
    }
    /// The value for the text of a box. Two settings are lists.
    pub fn text_value(id: Id, text: &str) -> Value { if matches!(id, "gttsLangs" | "gemExtraKeys") { json!(parts(text)) } else { json!(text.trim()) } }
    pub fn row_choose_bool(&mut self, id: Id, v: bool, cx: &mut Context<Self>) { if let Some(r) = find(id) { self.put(r, json!(v), cx) } }
    pub fn row_choose(&mut self, id: Id, v: String, cx: &mut Context<Self>) { if let Some(r) = find(id) { self.put(r, json!(v), cx) } }
}

#[cfg(test)]
mod tests {
    use super::{Kind, all, find};
    #[test]
    fn every_row_is_there_once_and_its_parent_exists() {
        let mut ids: Vec<_> = all().map(|r| r.id).collect();
        assert_eq!(ids.len(), 60);
        ids.sort(); ids.dedup();
        assert_eq!(ids.len(), 60);
        for r in all() {
            if !r.def.is_empty() { serde_json::from_str::<serde_json::Value>(r.def).unwrap(); }
            assert!(!r.key.is_empty() || !r.def.is_empty() || r.id == "profile", "{}", r.id);
            if r.dep.is_empty() { continue }
            let (id, values) = r.dep.trim_start_matches('!').split_once('=').unwrap_or((r.dep.trim_start_matches('!'), ""));
            match find(id).unwrap().kind { Kind::List(l) => assert!(values.split('|').all(|v| l.iter().any(|o| o.0 == v))), k => assert!(k == Kind::Check && values.is_empty()) }
        }
    }
}
