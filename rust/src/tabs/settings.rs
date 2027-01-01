//! The Settings tab: every setting in groups, a search, profiles, prompt templates, AI models and the picture of the reading card.
use crate::{card, parts::*, rows::{GROUPS, Kind, Row, all, find, number_text, same}, tabs::Tab, win::{Id, Win, thousands}};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::{collections::HashMap, time::{Duration, SystemTime, UNIX_EPOCH}};

#[derive(Default)]
pub struct Sets {
    /// Show only the rows that are not at their start value.
    pub only: bool,
    /// How many times this window sent settings. Only the answer to the newest one counts.
    pub saves: u64,
    pub profiles: Vec<Value>,
    /// Model names and a note, by the row they belong to.
    models: HashMap<Id, (Vec<String>, String)>,
    /// `/api/models`: every file that the server can download.
    pub assets: Value,
    /// A download ended just now.
    end: bool,
    watch: Option<Task<()>>,
    pub local: Value,
    /// Model files on this PC.
    found: Vec<Value>,
    /// A short answer below a row.
    notes: HashMap<Id, String>,
}

const LANES: [(&str, &str, &str, &str); 5] = [("openrouter", "OpenRouter", "openrouter_api_key", "openrouter_model"), ("google", "Google Gemini", "google_api_key", "google_model"), ("nim", "NVIDIA NIM", "nim_api_key", "nim_model"), ("local", "Offline model (this PC)", "", ""), ("lsa", "Centroid — free, instant", "", "")];
const LANE_IDS: [Id; 5] = ["lane-0", "lane-1", "lane-2", "lane-3", "lane-4"];
const NAME_MAX: usize = 40;
const PROMPTS_MAX: usize = 20;
/// These do not belong in a profile: they are about this PC, or the server makes them itself,
/// or an old profile would take away a newer key or template.
const NOT_IN_PROFILE: [&str; 12] = ["prompt_templates", "nim_api_key", "google_api_key", "gcloud_tts_api_key", "gemini_tts_extra_keys", "openrouter_api_key", "aligner_consent_launch", "aligner_consent_toggle", "nim_prompt", "nim_prompt_templates", "local_model_path", "hidden_voices"];

/// The model names for a provider when the server gives none.
fn spare(id: Id) -> &'static [&'static str] {
    match id {
        "googleModel" => &["gemini-3.6-flash", "gemini-flash-latest", "gemini-3.5-flash", "gemini-3.7-flash"],
        "openrouterModel" => &["openrouter/free", "google/gemini-2.5-flash", "openai/gpt-oss-120b", "anthropic/claude-haiku-4.5", "meta-llama/llama-3.3-70b-instruct", "deepseek/deepseek-chat-v3.1", "openrouter/auto"],
        _ => &[],
    }
}
pub fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
/// Every word of the search must be in the name, the group, the hint or the id.
pub fn matches(r: &Row, group: &str, q: &str) -> bool {
    let all = format!("{} {group} {} {} {}", r.name, r.id, r.hint, r.more).to_lowercase();
    q.to_lowercase().split_whitespace().all(|w| all.contains(w))
}
/// Providers put a whole JSON answer in an error. The user needs only its message.
fn plain(e: &str) -> String {
    let (head, body) = e.split_at(e.find('{').unwrap_or(e.len()));
    let said = body.split_once("\"message\":").and_then(|(_, m)| m.split('"').nth(1)).unwrap_or("");
    format!("{} {said}", head.trim()).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
}
fn cut(s: &str) -> String { s.trim().chars().take(NAME_MAX).collect() }
fn aligner(a: &Value) -> bool { a["engine"] == "aligner" }

struct Lane(SharedString, Theme);
impl Render for Lane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().px(px(10.)).py(px(5.)).rounded(px(8.)).border_1().border_color(self.1.accent).bg(self.1.card).text_color(self.1.fg).font_family("Segoe UI").text_size(px(13.)).child(self.0.clone()) }
}
#[derive(Clone)]
struct LaneDrag(usize, SharedString);

impl Win {
    pub fn sets_load(&mut self, cx: &mut Context<Self>) {
        self.profiles_load(cx);
        self.models_watch(cx);
        self.call(cx, |api| api.get("/api/google-tts/usage").unwrap_or_default(), |w, r, cx| { w.usage = r; cx.notify() });
        self.local_state(cx);
        for id in ["nimModel", "googleModel", "openrouterModel"] { if !self.sets.models.contains_key(id) { self.model_names(id, cx) } }
    }
    /// The state of the offline model. The server needs two seconds for it when the model is not loaded.
    pub fn local_state(&self, cx: &mut Context<Self>) { self.call(cx, |api| api.get("/api/summarize/local/status").unwrap_or_default(), |w, r, cx| { w.sets.local = r; cx.notify() }) }
    /// Ctrl+, : the page with the search ready to type.
    pub fn settings_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_go(Tab::Settings, window, cx);
        let f = self.field("setSearch", "Search every setting… (Ctrl+K works in every tab)", false, window, cx);
        f.update(cx, |f, cx| f.select_all(cx));
        let h = f.read(cx).focus.clone();
        window.focus(&h, cx);
    }
    /// Show one row: from Ctrl+K.
    pub fn settings_show(&mut self, r: &'static Row, window: &mut Window, cx: &mut Context<Self>) {
        self.sets.only = false;
        self.settings_open(window, cx);
        self.field_set("setSearch", r.name, cx);
        cx.notify();
    }
    /// The text boxes and areas show the values of the settings again.
    pub fn boxes_fresh(&mut self, saved: Vec<Id>, cx: &mut Context<Self>) {
        for id in saved {
            let v = self.row_value(id);
            if !self.areas.contains_key(id) { if self.field_text(id, cx) != v { self.field_set(id, &v, cx) } }
            else if self.area_text(id) != v { self.areas.remove(id); }
        }
    }
    /// The boxes that hold the saved value. The others have text that is not saved yet: do not touch them.
    pub fn boxes_saved(&self, cx: &App) -> Vec<Id> {
        let line = all().filter(|r| matches!(r.kind, Kind::Text | Kind::Key)).filter(|r| self.fields.contains_key(r.id) && same(&Self::text_value(r.id, &self.field_text(r.id, cx)), &self.get(r))).map(|r| r.id);
        line.chain(["nimPrompt", "gemTtsStyle"].into_iter().filter(|id| self.areas.contains_key(id) && self.area_text(id) == self.row_value(id))).collect()
    }
    /// Save the text of a box, when it is a setting and it is new.
    pub fn box_keep(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(r) = find(id).filter(|r| matches!(r.kind, Kind::Text | Kind::Key)) else { return };
        let v = Self::text_value(id, &self.field_text(id, cx));
        // A key combination must not be empty.
        if r.key.starts_with("hotkeys.") && v == "" { let old = self.row_value(id); return self.field_set(id, &old, cx) }
        if !same(&v, &self.get(r)) { self.put(r, v, cx) }
    }
    fn note_on(&mut self, id: Id, text: impl Into<String>, cx: &mut Context<Self>) { self.sets.notes.insert(id, text.into()); cx.notify() }

    // ---- profiles -------------------------------------------------------------------------

    pub fn profiles_load(&self, cx: &mut Context<Self>) { self.call(cx, |api| api.get("/api/profiles").unwrap_or_default(), |w, mut r, cx| w.profiles_new(&mut r, cx)) }
    fn profiles_new(&mut self, r: &mut Value, cx: &mut Context<Self>) { if let Value::Array(a) = r["items"].take() { self.sets.profiles = a } cx.notify() }
    /// Every setting as it is now, for a profile.
    fn settings_now(&self) -> Value {
        let mut v = self.set.clone();
        for (k, x) in [("lang", json!(self.lang)), ("voice", json!(self.voice)), ("speed", json!(self.speed)), ("voices", json!(self.voices)), ("expressive_style", json!(self.style)), ("expressive_pace", json!(self.pace))] { v[k] = x }
        if let Some(o) = v.as_object_mut() { for k in NOT_IN_PROFILE { o.remove(k); } }
        v
    }
    /// The first profile whose every value is the value now.
    pub fn profile_now(&self) -> Option<String> {
        if self.set.is_null() { return None }
        let now = self.settings_now();
        self.sets.profiles.iter().find(|p| p["settings"].as_object().is_some_and(|s| s.iter().all(|(k, v)| {
            if k == "voice" { self.full_voice(v.as_str().unwrap_or("")) == self.voice } else { now.get(k).is_none_or(|n| same(n, v)) }
        }))).and_then(|p| p["name"].as_str().map(String::from))
    }
    pub fn profile_list(&self) -> Vec<Opt> {
        let mut l: Vec<Opt> = self.sets.profiles.iter().filter_map(|p| p["name"].as_str()).map(|n| (Some(n.to_string()), n.to_string())).collect();
        if self.profile_now().is_none() { l.insert(0, (Some(String::new()), if l.is_empty() { "No profile yet" } else { "Custom" }.into())) }
        l
    }
    pub fn profile_go(&mut self, name: String, cx: &mut Context<Self>) {
        if name.is_empty() { return }
        // First the values that are not saved yet, then the profile: in one piece of work, so the order is sure.
        let sent = std::mem::take(&mut self.dirty);
        self.sets.saves += 1;
        let (first, wanted) = (Value::Object(sent.clone()), name.clone());
        self.call(cx, move |api| {
            if first.as_object().is_some_and(|o| !o.is_empty()) { api.post("/api/settings", &first)?; }
            let all = api.get("/api/profiles")?;
            let mut p = all["items"].as_array().into_iter().flatten().find(|p| p["name"] == wanted.as_str()).ok_or("This profile is no longer there.")?["settings"].clone();
            // A profile from the old window has keys and templates in it. The ones of today stay.
            if let Some(o) = p.as_object_mut() { for k in NOT_IN_PROFILE { o.remove(k); } }
            api.post("/api/settings", &p)?;
            api.get("/api/settings")
        }, move |w, r, cx| match r {
            Ok(set) => { w.take_settings(set, cx); w.tell(format!("Profile “{name}” is on."), cx) }
            Err(e) => w.unsaved(sent, e, cx),
        });
    }
    pub fn profile_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.profile_now().unwrap_or_default();
        self.ask("Save these settings", "Give the profile a name. A profile with the same name gets the new values. Your API keys, prompt templates and hidden voices are not part of it.", "Save", Some(&name), window, cx, |w, name, _, cx| {
            let name = cut(&name);
            let body = json!({"name": name, "settings": w.settings_now()});
            w.call(cx, move |api| api.post("/api/profiles", &body), move |w, r, cx| match r { Ok(mut r) => { w.profiles_new(&mut r, cx); w.tell(format!("Profile “{name}” is saved."), cx) } Err(e) => w.complain(e, cx) });
        });
    }
    pub fn profile_forget(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(format!("Forget the profile “{name}”?"), "Only the profile goes away. No setting changes.", "Forget", None, window, cx, move |w, _, _, cx| {
            let path = format!("/api/profiles/{}", encode(&name));
            w.call(cx, move |api| api.json("DELETE", &path, None), |w, r, cx| match r { Ok(mut r) => w.profiles_new(&mut r, cx), Err(e) => w.complain(e, cx) });
        });
    }
    pub fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let n = all().filter(|r| r.kind != Kind::Key && self.changed(r)).count();
        if n == 0 { return self.tell("Every setting has its start value.", cx) }
        self.ask("Set everything back?", format!("{n} settings get their start value. Your API keys, prompt templates, profiles and hidden voices stay."), "Set back", None, window, cx, |w, _, _, cx| {
            let recent = w.local.get("recent").cloned();
            let ids: Vec<Id> = all().filter(|r| r.kind != Kind::Key && w.changed(r)).map(|r| r.id).collect();
            let mine = w.voices.clone();
            for r in ids.iter().filter_map(|id| find(id)) { let d = w.def(r); w.put(r, d, cx) }
            // A new voice is also remembered for its language. Here the user did not choose it.
            if w.voices != mine { w.voices = mine.clone(); w.keep("voices", Value::Object(mine), cx) }
            w.keep_local("recent", recent.unwrap_or(json!([])), cx);
            w.boxes_fresh(ids, cx);
        });
    }

    // ---- prompt templates -----------------------------------------------------------------

    pub fn templates(&self) -> &[Value] { self.set["prompt_templates"].as_array().map_or(&[], |a| a) }
    fn template(&self) -> Option<&Value> { let now = self.set["prompt_active"].as_str().filter(|s| !s.is_empty())?; self.templates().iter().find(|p| p["id"] == now) }
    pub fn prompt_text(&self) -> String { self.template().map_or(&self.cfg["default_prompt"], |p| &p["text"]).as_str().unwrap_or("").to_string() }
    fn prompts_keep(&mut self, list: Vec<Value>, active: &str, cx: &mut Context<Self>) {
        // With an empty list the server takes the old copies back, so empty them too.
        if list.is_empty() { self.keep("nim_prompt", json!(""), cx); self.keep("nim_prompt_templates", json!(["", "", ""]), cx) }
        self.keep("prompt_templates", json!(list), cx);
        self.keep("prompt_active", json!(active), cx);
        // The server writes this copy itself. History needs it before the answer comes.
        self.set["nim_prompt"] = json!(self.template().map(|p| p["text"].clone()).unwrap_or(json!("")));
    }
    /// A new template with this text. False: the list is full.
    fn prompt_add(&mut self, name: &str, text: &str, cx: &mut Context<Self>) -> bool {
        let mut list = self.templates().to_vec();
        if list.len() >= PROMPTS_MAX { self.note_on("tplPick", format!("There are {PROMPTS_MAX} templates. Delete one first."), cx); return false }
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut n = time.subsec_nanos() & 0xff_ffff;
        while list.iter().any(|p| p["id"] == format!("t_{n:06x}")) { n = (n + 1) & 0xff_ffff }
        let id = format!("t_{n:06x}");
        list.push(json!({"id": id, "name": cut(name), "text": text, "created": time.as_secs()}));
        self.sets.notes.remove("tplPick");
        self.prompts_keep(list, &id, cx);
        true
    }
    /// The user typed in the prompt. The built-in text stays as it is: typing makes a copy.
    pub fn prompt_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        if text == self.prompt_text() { return }
        let Some(id) = self.template().map(|p| p["id"].clone()) else {
            if self.prompt_add("Built-in (copy)", text, cx) { self.note_on("tplPick", "You changed the built-in text, so this is a copy.", cx) }
            return
        };
        let mut list = self.templates().to_vec();
        for p in &mut list { if p["id"] == id { p["text"] = json!(text) } }
        self.prompts_keep(list, id.as_str().unwrap_or(""), cx);
    }
    fn prompt_new(&mut self, copy: bool, cx: &mut Context<Self>) {
        let (name, text) = if copy { (format!("{} (copy)", self.value_text("tplPick")), self.prompt_text()) } else { (format!("New prompt {}", self.templates().len() + 1), "Summarize <source_text> in {sentences} sentences.".into()) };
        if self.prompt_add(&name, &text, cx) { self.areas.remove("nimPrompt"); }
    }
    fn prompt_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.template().cloned() else { return };
        let old = p["name"].as_str().unwrap_or("").to_string();
        self.ask("Rename the template", "", "Rename", Some(&old), window, cx, move |w, name, _, cx| {
            let mut list = w.templates().to_vec();
            for q in &mut list { if q["id"] == p["id"] { q["name"] = json!(cut(&name)) } }
            w.prompts_keep(list, p["id"].as_str().unwrap_or(""), cx);
        });
    }
    fn prompt_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.template().cloned() else { return };
        self.ask(format!("Delete “{}”?", p["name"].as_str().unwrap_or("")), "The built-in prompt becomes active.", "Delete", None, window, cx, move |w, _, _, cx| {
            let list = w.templates().iter().filter(|q| q["id"] != p["id"]).cloned().collect();
            w.prompts_keep(list, "", cx);
            w.areas.remove("nimPrompt");
        });
    }

    // ---- models ---------------------------------------------------------------------------

    fn model_names(&self, id: Id, cx: &mut Context<Self>) {
        let path = match id { "nimModel" => "/api/nim/models", "googleModel" => "/api/google/models", _ => "/api/openrouter/models" };
        self.call(cx, move |api| api.get(path), move |w, r, cx| {
            let s = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
            let new = match r {
                Ok(v) => {
                    let names = v["models"].as_array().into_iter().flatten().filter_map(s).collect::<Vec<_>>();
                    let note = s(&v["warning"]).map(|e| format!("{} — this is the built-in list.", plain(&e))).unwrap_or_else(|| if v["offline"] == true { "The server is set to offline: this is the built-in list.".into() } else if v["source"] == "fallback" { "This is the built-in list. With a key, you get the list of the provider.".into() } else { format!("{} models from the provider.", names.len()) });
                    (names, note)
                }
                Err(e) => (vec![], format!("No list: {e}")),
            };
            w.sets.models.insert(id, new);
            cx.notify();
        });
    }
    pub fn model_list(&self, id: Id) -> Vec<Opt> {
        let now = self.row_value(id);
        let mut names: Vec<String> = self.sets.models.get(id).map(|m| m.0.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| spare(id).iter().map(|s| s.to_string()).collect());
        if !now.is_empty() && !names.contains(&now) { names.insert(0, now) }
        names.into_iter().map(|n| (Some(n.clone()), n)).collect()
    }
    /// Read the list of files, and read it again while one downloads.
    pub fn models_watch(&mut self, cx: &mut Context<Self>) {
        self.sets.watch = Some(cx.spawn(async move |this, cx| loop {
            let Ok(api) = this.read_with(cx, |w, _| w.api.clone()) else { break };
            let r = cx.background_executor().spawn(async move { api.get("/api/models").ok() }).await;
            let busy = this.update(cx, |w, cx| {
                let was = w.down_busy();
                if let Some(r) = r { w.sets.assets = r }
                cx.notify();
                let busy = w.down_busy();
                if was && !busy { w.sets.end = true }
                busy
            }).unwrap_or(false);
            if !busy {
                // Not inside the update above: `down_end` starts a new watch in place of this one.
                this.update(cx, |w, cx| if std::mem::take(&mut w.sets.end) { cx.spawn(async move |this, cx| { this.update(cx, |w, cx| w.down_end(cx)).ok(); }).detach() }).ok();
                break;
            }
            cx.background_executor().timer(Duration::from_millis(1000)).await;
        }));
    }
    fn files(&self) -> impl Iterator<Item = &Value> { self.sets.assets["assets"].as_array().into_iter().flatten() }

    /// Exact word times need one more model. Ask before the download.
    fn aligner_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.files().any(aligner) || self.files().any(|a| aligner(a) && a["present"] == true) || self.sets.assets["busy"] == true { return }
        self.keep("aligner_consent_toggle", json!("no"), cx);
        let size = self.voc.packs["packs"].as_array().into_iter().flatten().find(|p| p["id"] == "aligner").and_then(|p| p["bytes_total"].as_f64()).unwrap_or(3.17e8);
        self.ask("Download the model for exact word times?", format!("The file has {}. It downloads one time. Without it, the window estimates the word times.", megabytes(size)), "Download", None, window, cx, |w, _, _, cx| {
            w.keep("aligner_consent_toggle", json!("yes"), cx);
            w.down_start("/api/packs/aligner/install".into(), json!({}), vec![], cx);
        });
    }
    /// A change that comes from a mouse or a key: some values ask something first.
    pub fn flip(&mut self, r: &'static Row, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.get(r) != true;
        self.put(r, json!(on), cx);
        if on && r.id == "wordTimingAccurate" && self.set["aligner_consent_toggle"] == "" { self.aligner_offer(window, cx) }
    }

    /// Check a model file and use it. None: the text of the box. Empty: the copy that the app downloads.
    pub fn model_use(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let path = path.unwrap_or_else(|| self.field_text("localModelPath", cx)).trim().trim_matches('"').to_string();
        self.note_on("localModelPath", "Looking at the file…", cx);
        let body = json!({"path": path});
        self.call(cx, move |api| api.post("/api/summarize/local/model", &body), move |w, r, cx| match r {
            Ok(r) => {
                w.set["local_model_path"] = json!(path);
                w.local_state(cx);
                w.field_set("localModelPath", &path, cx);
                w.note_on("localModelPath", format!("Saved: {}.", r["why"].as_str().unwrap_or("")), cx);
            }
            Err(e) => w.note_on("localModelPath", format!("Not saved: {e}"), cx),
        });
    }

    // ---- summarizer order -----------------------------------------------------------------

    fn lanes(&self) -> Vec<(String, bool)> { self.set["summarize_chain"].as_array().into_iter().flatten().filter_map(|l| Some((l["id"].as_str()?.to_string(), l["on"] == true))).collect() }
    fn lanes_keep(&mut self, l: Vec<(String, bool)>, cx: &mut Context<Self>) {
        self.put(find("chain").unwrap(), json!(l.into_iter().map(|(id, on)| json!({"id": id, "on": on})).collect::<Vec<_>>()), cx);
        // The order counts only for this summarizer.
        if self.row_value("sumAlgo") != "chain" { self.row_choose("sumAlgo", "chain".into(), cx) }
    }
    fn lane_move(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut l = self.lanes();
        if from == to || from >= l.len() || to >= l.len() { return }
        let x = l.remove(from);
        l.insert(to, x);
        self.lanes_keep(l, cx);
        window.focus(&self.handle(LANE_IDS[to], cx), cx);
    }
    fn lane_flip(&mut self, i: usize, cx: &mut Context<Self>) { let mut l = self.lanes(); if let Some(x) = l.get_mut(i) { x.1 = !x.1 } self.lanes_keep(l, cx) }
    fn lane_list(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let list = self.lanes();
        let n = list.len().min(LANE_IDS.len());
        div().flex().flex_col().gap(px(5.)).children(list.into_iter().take(n).enumerate().map(|(i, (id, on))| {
            let (_, name, key, model) = LANES.iter().find(|l| l.0 == id).copied().unwrap_or(("", "?", "", ""));
            let state = match id.as_str() {
                "lsa" => "free · always works".to_string(),
                "local" => if self.sets.local["installed"] == true { "ready".into() } else { "not installed — skipped".into() },
                _ if self.set[key].as_str().unwrap_or("").is_empty() => "no key — skipped".into(),
                _ => format!("key set · {}", self.set[model].as_str().unwrap_or("")),
            };
            let h = self.handle(LANE_IDS[i], cx);
            let look = h.is_focused(window);
            let drag = LaneDrag(i, name.into());
            div().id(LANE_IDS[i]).role(Role::ListItem).aria_label(format!("{}. {name}, {}, {state}", i + 1, if on { "on" } else { "off" })).track_focus(&h).flex().items_center().gap(px(10.)).px(px(8.)).h(px(38.)).rounded(px(8.)).border_1().border_color(if look { t.accent } else { t.line }).bg(t.field)
                .child(div().w(px(18.)).text_color(t.muted).cursor_grab().child("⠿")).child(div().w(px(14.)).text_color(t.muted).child((i + 1).to_string()))
                .child(check(t, ("lane-on", i), "", on, true).aria_label(name).on_click(cx.listener(move |w, _, _, cx| w.lane_flip(i, cx))))
                .child(div().when(!on, |d| d.opacity(0.55)).child(name)).child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(t.muted).child(state))
                .child({ let b = button(t, ("lane-up", i), "↑", Look::Small, i > 0).aria_label(format!("{name}: up")); if i > 0 { b.on_click(cx.listener(move |w, _, window, cx| w.lane_move(i, i - 1, window, cx))) } else { b } })
                .child({ let b = button(t, ("lane-down", i), "↓", Look::Small, i + 1 < n).aria_label(format!("{name}: down")); if i + 1 < n { b.on_click(cx.listener(move |w, _, window, cx| w.lane_move(i, i + 1, window, cx))) } else { b } })
                .on_drag(drag, move |d, _, _, cx| { let s = d.1.clone(); cx.new(|_| Lane(s, t)) })
                .drag_over::<LaneDrag>(move |s, _, _, _| s.border_color(t.accent).bg(t.hover))
                .on_drop(cx.listener(move |w, d: &LaneDrag, window, cx| w.lane_move(d.0, i, window, cx)))
                .on_key_down(cx.listener(move |w, e: &KeyDownEvent, window, cx| {
                    if !w.handle(LANE_IDS[i], cx).is_focused(window) { return }
                    let to = match e.keystroke.key.as_str() { "up" => i.saturating_sub(1), "down" => (i + 1).min(n - 1), "home" => 0, "end" => n - 1, "space" => { w.lane_flip(i, cx); return cx.stop_propagation() } _ => return };
                    if e.keystroke.modifiers.alt { w.lane_move(i, to, window, cx) } else { window.focus(&w.handle(LANE_IDS[to], cx), cx) }
                    cx.stop_propagation();
                    cx.notify();
                }))
        }))
    }

    // ---- the reading card -----------------------------------------------------------------

    fn card_view(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let (rows, pt, wide) = (self.number("overlayRows"), self.number("overlayFontSize"), self.number("overlayWidth"));
        // A row of Segoe UI is 1.33 times its size, and one point is 4/3 of a pixel.
        let (line, head) = (card::line(pt), card::line(8.));
        let high = card::height(rows, line, head);
        let screen = window.display(cx).map_or(size(px(1920.), px(1080.)), |d| d.bounds().size);
        let (sw, sh) = (f32::from(screen.width) as f64, f32::from(screen.height) as f64);
        let part = 168. / sw;
        let top = sh - 110. - high;
        let off = top < 0. || wide > sw;
        let p = |v: f64| px(v as f32);
        let mini = div().relative().flex_none().w(px(168.)).h(p(sh * part)).rounded(px(4.)).border_1().border_color(t.muted).bg(t.field).overflow_hidden()
            .child(div().absolute().left(p((sw - wide) / 2. * part)).top(p(top.max(0.) * part)).w(p((wide * part).max(2.))).h(p((high * part).max(2.))).rounded(px(2.)).bg(if off { t.error } else { t.accent }));
        let fact = |k: &str, v: String| div().flex().gap(px(8.)).child(div().w(px(56.)).text_color(t.muted).child(k.to_string())).child(v);
        let facts = div().flex().flex_col().text_size(px(12.)).line_height(px(18.)).child(fact("Card", format!("{wide:.0} × {high:.0} px"))).child(fact("Screen", format!("{sw:.0} × {sh:.0} px")))
            .child(fact("Covers", format!("{:.0} % of the screen", (wide * high / (sw * sh)).min(1.) * 100.))).child(fact("Row", format!("{:.0} px at {pt:.0} pt", line + 7.)))
            .when(off, |d| d.child(div().text_color(t.error).child("The card is bigger than its place. It would go over the edge of the screen.")));
        let sample = [("This is the reading card. ", rgb(0x666c76), None), ("It ", rgb(0xcdd3dc), Some(rgb(0x24272c))), ("appears", rgb(0xff4d4d), Some(rgb(0x3b2226))), (" over whatever window you pressed the hotkey in, and it takes itself away when the read ends.", rgb(0xcdd3dc), Some(rgb(0x24272c))), (" The sentence being read is tinted and the spoken word is red. Change the size until this looks right, then close the card.", rgb(0xcdd3dc), None)];
        let (mut text, mut runs) = (String::new(), vec![]);
        for (s, color, back) in sample { let from = text.len(); text.push_str(s); runs.push((from..text.len(), HighlightStyle { color: Some(color.into()), background_color: back.map(Into::into), ..Default::default() })) }
        let live = div().flex_none().w(p(wide)).h(p(high)).rounded(px(18.)).bg(rgb(0x1b1d21)).pt(px(16.)).px(px(22.)).pb(px(13.)).flex().flex_col()
            .child(div().h(p(head)).mb(px(7.)).text_size(p(8. * 4. / 3.)).line_height(p(head)).font_weight(FontWeight::BOLD).text_color(rgb(0x767c86)).child("Reading  ·  1x"))
            .child(div().h(p(rows * (line + 7.))).overflow_hidden().text_size(p(pt * 4. / 3.)).line_height(p(line + 7.)).child(StyledText::new(text).with_highlights(runs)))
            .child(div().mt(px(11.)).h(px(3.)).rounded(px(2.)).bg(rgb(0x2b2e34)).child(div().h_full().w(relative(0.38)).bg(rgb(0xff4d4d))));
        div().flex().flex_col().gap(px(8.)).child(div().flex().gap(px(14.)).child(mini).child(facts))
            .child(small(t, "True size:"))
            .child(div().id("card-live").w_full().overflow_x_scroll().restrict_scroll_to_axis().child(live))
    }

    // ---- the page -------------------------------------------------------------------------

    /// The text below a row, and its buttons.
    pub fn row_more(&mut self, r: &'static Row, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme();
        let mut out: Vec<AnyElement> = vec![];
        let b = |id: Id, text: &str, on: bool| button(t, id, text.to_string(), Look::Small, on);
        let bar = || div().flex().flex_wrap().items_center().gap(px(6.));
        let mut note = self.sets.notes.get(r.id).cloned().unwrap_or_default();
        match r.id {
            "profile" => {
                let now = self.profile_now();
                let names: Vec<String> = self.sets.profiles.iter().filter_map(|p| p["name"].as_str().map(String::from)).collect();
                let gone = now.clone();
                out.push(bar().children(names.into_iter().enumerate().map(|(i, n)| { let on = Some(&n) == now.as_ref(); let go = n.clone(); button(t, ("prof", i), n, if on { Look::On } else { Look::Small }, true).on_click(cx.listener(move |w, _, _, cx| w.profile_go(go.clone(), cx))) }))
                    .child(b("setSaveProfile", "+ Save these settings", true).on_click(cx.listener(|w, _, window, cx| w.profile_save(window, cx))))
                    .children(gone.map(|n| b("setForget", "Forget this one", true).on_click(cx.listener(move |w, _, window, cx| w.profile_forget(n.clone(), window, cx))))).into_any_element());
            }
            "speed" => out.extend(self.speed_help(cx).map(IntoElement::into_any_element)),
            "wordTimingAccurate" if self.on("wordTimingAccurate") && self.on("wordHighlightEnabled") && self.files().any(aligner) => {
                let there = self.files().any(|a| aligner(a) && a["present"] == true);
                let part = self.files().find(|a| aligner(a) && matches!(a["state"].as_str(), Some("downloading" | "verifying" | "waiting"))).map(|a| a["fraction"].as_f64().unwrap_or(0.));
                if matches!(self.lang.as_str(), "ru" | "uk" | "bg" | "el" | "ar" | "hi" | "ja" | "ko" | "zh") { note = "Exact word times work only for languages with Latin letters. The window estimates the times.".into() }
                else if let Some(p) = part { note = format!("The model for word times downloads: {:.0} %", p * 100.) }
                else if !there { note = "The model is not installed. The window estimates the word times.".into(); out.push(bar().child(b("alignerHintBtn", "Download model", true).on_click(cx.listener(|w, _, window, cx| w.aligner_offer(window, cx)))).into_any_element()) }
            }
            "overlayWidth" => {
                out.push(self.card_view(window, cx).into_any_element());
                out.push(bar().child(b("overlayTestBtn", "Show test card", true).on_click(cx.listener(|w, _, _, cx| {
                    w.card_open(true, cx);
                    w.note_on("overlayWidth", "The card is on your screen for a few seconds.", cx);
                }))).into_any_element());
            }
            "tplPick" => {
                let own = self.template().is_some();
                let ren = b("tplRename", "Rename", own);
                let del = b("tplDelete", "Delete", own);
                out.push(bar().child(b("tplNew", "+ New", true).on_click(cx.listener(|w, _, _, cx| w.prompt_new(false, cx)))).child(b("tplCopy", "Copy", true).on_click(cx.listener(|w, _, _, cx| w.prompt_new(true, cx))))
                    .child(if own { ren.on_click(cx.listener(|w, _, window, cx| w.prompt_name(window, cx))) } else { ren }).child(if own { del.on_click(cx.listener(|w, _, window, cx| w.prompt_delete(window, cx))) } else { del }).into_any_element());
            }
            "nimPrompt" => {
                let n = self.prompt_text().chars().count();
                if n > 4000 { note = format!("The text has {} characters. The server keeps only the first 4 000.", thousands(n as u64)) }
            }
            "chain" => out.push(self.lane_list(window, cx).into_any_element()),
            "nimModel" | "googleModel" | "openrouterModel" => {
                note = self.sets.models.get(r.id).map_or("The window asks for the list…".into(), |m| m.1.clone());
                out.push(bar().child(button(t, (r.id, 1usize), "Refresh models", Look::Small, true).on_click(cx.listener(move |w, _, _, cx| { w.sets.models.remove(r.id); w.model_names(r.id, cx); cx.notify() }))).into_any_element());
            }
            "gttsLangs" => {
                let u = &self.usage;
                let has = u["key_set"] == true;
                let line = if !has { "No key. The app stops at 90 % of the free characters of each month.".to_string() } else { format!("Used in {} (the month of Google, Pacific time). {} voices in the list. The app stops at the end of each bar: 90 % of the free characters of Google.", u["month"].as_str().unwrap_or("?"), u["voices"]) };
                if has { for (name, v) in u["tiers"].as_object().into_iter().flatten() {
                    let (used, limit) = (v["used"].as_u64().unwrap_or(0), v["limit"].as_u64().unwrap_or(0));
                    let part = if limit > 0 { (used as f64 / limit as f64).min(1.) } else { 1. };
                    out.push(div().flex().items_center().gap(px(10.)).text_size(px(12.)).child(div().w(px(80.)).child(name.clone()))
                        .child(div().flex_1().h(px(6.)).rounded_full().bg(t.line).overflow_hidden().child(div().h_full().w(relative(part as f32)).rounded_full().bg(if part >= 1. { t.error } else if part >= 0.75 { t.warn_fg } else { t.accent })))
                        .child(div().w(px(150.)).text_align(TextAlign::Right).child(format!("{} / {}", thousands(used), thousands(limit)))).into_any_element());
                } }
                let more = u["error"].as_str().filter(|e| !e.is_empty()).map(|e| format!(" {e}")).unwrap_or_default();
                note = if note.is_empty() { line + &more } else { format!("{note} {line}{more}") };
                out.push(bar().child(b("gttsRefresh", "Refresh voices", has)
                    .when(has, |b| b.on_click(cx.listener(|w, _, _, cx| {
                        w.note_on("gttsLangs", "The window asks Google for the voices…", cx);
                        w.call(cx, |api| { let r = api.post("/api/google-tts/voices", &json!({}))?; Ok::<_, String>((r, api.get("/api/google-tts/usage")?, api.get("/api/config")?)) }, |w, r, cx| {
                            let s = match r { Ok((r, u, c)) => { (w.usage, w.cfg) = (u, c); format!("Google has {} voices. {} speak your languages.", r["fetched"], r["shown"]) } Err(e) => e };
                            w.note_on("gttsLangs", s, cx);
                        });
                    })))).into_any_element());
            }
            "gttsProject" => {
                let go = |page: &'static str| move |w: &mut Win, _: &ClickEvent, _: &mut Window, cx: &mut Context<Win>| w.call(cx, move |api| api.post(&format!("/api/google-tts/console/{page}"), &json!({})), |w, r, cx| if let Err(e) = r { w.complain(e, cx) });
                out.push(bar().child(b("gttsOpenBilling", "Google billing report ↗", true).on_click(cx.listener(go("billing")))).child(b("gttsOpenTraffic", "Google API traffic ↗", true).on_click(cx.listener(go("traffic")))).into_any_element());
            }
            "localModelPath" => {
                let l = &self.sets.local;
                let m = &l["model_info"];
                let state = if l.is_null() || self.tabs.now == Tab::Voices { String::new() } else if l["installed"] != true { format!("Not ready. The Voices tab downloads the model ({}).", megabytes(m["expected_bytes"].as_f64().unwrap_or(0.))) }
                    else { format!("In use: {}, {}, {}. llama.cpp {}. {}", m["display_name"].as_str().or(m["name"].as_str()).unwrap_or(""), megabytes(m["bytes"].as_f64().unwrap_or(0.)), m["source"].as_str().unwrap_or(""), l["llama"]["build"].as_str().unwrap_or(""), if l["running"] == true { "It is loaded." } else { "It is not loaded." }) };
                if self.fields.contains_key(r.id) && self.field_text(r.id, cx).trim() != self.row_value(r.id) && !note.starts_with("Not saved") { note = "This path is not saved yet. Press “Use this file”.".into() }
                note = format!("{note} {state}").trim().to_string();
                let ready = l["installed"] == true;
                out.push(bar().child(b("localFind", "Find on this PC", true).on_click(cx.listener(|w, _, _, cx| {
                        w.note_on("localModelPath", "Looking for model files…", cx);
                        w.call(cx, |api| api.get("/api/summarize/local/models"), |w, r, cx| {
                            let s = match r { Ok(mut v) => { w.sets.found = match v["candidates"].take() { Value::Array(a) => a, _ => vec![] }; match w.sets.found.len() { 0 => "No model file on this PC.".into(), n => format!("{n} found. Press one to use it.") } } Err(e) => e };
                            w.note_on("localModelPath", s, cx);
                        });
                    }))).child(b("localUse", "Use this file", true).on_click(cx.listener(|w, _, _, cx| w.model_use(None, cx))))
                    .child(b("localLoad", "Load model now", ready).when(ready, |b| b.on_click(cx.listener(|w, _, _, cx| {
                        w.note_on("localModelPath", "The model loads. This can take ten seconds…", cx);
                        w.call(cx, |api| api.post("/api/summarize/local/preload", &json!({})), |w, r, cx| { let s = match r { Ok(r) => { w.local_state(cx); format!("Loaded in {} s.", r["seconds"]) } Err(e) => e }; w.note_on("localModelPath", s, cx) });
                    })))).into_any_element());
                out.extend(self.sets.found.iter().enumerate().map(|(i, f)| {
                    let path = f["path"].as_str().unwrap_or("").to_string();
                    button(t, ("found", i), format!("{path} — {}{}", megabytes(f["bytes"].as_f64().unwrap_or(0.)), if f["is_pinned_model"] == true { " — the right model" } else { "" }), Look::Small, true).justify_start().max_w_full().overflow_hidden().on_click(cx.listener(move |w, _, _, cx| w.model_use(Some(path.clone()), cx))).into_any_element()
                }));
            }
            id if id.starts_with("hk") => note = "Example: ctrl+alt+s. Press Enter to save.".into(),
            _ => {}
        }
        if !note.is_empty() { out.push(small(t, note).into_any_element()) }
        out
    }
    /// The control of a setting. Ctrl+K draws the same one.
    pub fn control(&mut self, r: &'static Row, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        match r.kind {
            Kind::Check => div().child(check(t, r.id, "", self.get(r) == true, true).aria_label(r.name).on_click(cx.listener(move |w, _, window, cx| w.flip(r, window, cx)))),
            Kind::List(_) => self.select(r.id, r.name, false, Some(260.), true, window, cx),
            Kind::Slide(..) => div().w(px(260.)).flex().items_center().gap(px(12.)).child(div().flex_1().px(px(8.)).child(self.slider(r.id, r.name, true, window, cx))).child(div().w(px(56.)).text_align(TextAlign::Right).child(number_text(self.number(r.id), r))),
            Kind::Text | Kind::Key => {
                let new = !self.fields.contains_key(r.id);
                let b = self.text_box(r.id, if r.kind == Kind::Key { "not set" } else { "" }, r.kind == Kind::Key, window, cx).w(px(260.));
                if new { let v = self.row_value(r.id); self.field_set(r.id, &v, cx) }
                b
            }
            Kind::Lines | Kind::Chain => div(),
        }
    }
    fn row_view(&mut self, r: &'static Row, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let (dead, changed) = (self.dead(r), self.changed(r));
        let name = div().flex().flex_wrap().items_center().gap(px(7.)).when(changed, |d| d.child(div().size(px(7.)).rounded_full().bg(t.accent)))
            .child(div().font_weight(FontWeight::MEDIUM).child(r.name))
            .when(r.key.is_empty() && !matches!(r.id, "profile" | "dictOn"), |d| d.child(div().px(px(6.)).rounded(px(5.)).bg(t.code).text_size(px(11.)).line_height(px(16.)).text_color(t.muted).child("this window")))
            .children(dead.clone().map(|d| div().min_w_0().text_size(px(12.)).text_color(t.warn_fg).child(d)));
        let left = div().flex_1().min_w_0().when(dead.is_some(), |d| d.opacity(0.6)).child(name).when(!r.hint.is_empty(), |d| d.child(small(t, r.hint)));
        let reset = changed.then(|| tip(button(t, SharedString::from(format!("reset-{}", r.id)), "Reset", Look::Small, true), t, "Back to the start value").on_click(cx.listener(move |w, _, _, cx| { let d = w.def(r); w.put(r, d, cx); w.boxes_fresh(vec![r.id], cx) })));
        let line = div().flex().items_start().gap(px(12.)).child(left).child(self.control(r, window, cx).flex_none()).child(div().w(px(56.)).flex_none().flex().justify_end().children(reset));
        let lines = (r.kind == Kind::Lines).then(|| self.area(r.id, "", 150., window, cx));
        div().py(px(9.)).flex().flex_col().gap(px(7.)).child(line).children(lines).children(self.row_more(r, window, cx))
    }
    pub fn settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        if self.set.is_null() { return div().text_color(t.muted).child("The settings come from the speech server. It is not there yet.") }
        let search = self.text_box("setSearch", "Search every setting… (Ctrl+K works in every tab)", false, window, cx);
        let q = self.field_text("setSearch", cx);
        let show: Vec<(&'static crate::rows::Group, Vec<&'static Row>)> = GROUPS.iter().map(|g| (g, g.rows.iter().filter(|r| (!self.sets.only || self.changed(r)) && matches(r, g.name, &q)).collect::<Vec<_>>())).filter(|g| !g.1.is_empty()).collect();
        let (n, changed) = (show.iter().map(|g| g.1.len()).sum::<usize>(), all().filter(|r| self.changed(r)).count());
        let top = div().flex_none().flex().items_center().gap(px(10.)).child(search.flex_1())
            .child(button(t, "setOnly", "Only changed", if self.sets.only { Look::On } else { Look::Small }, true).aria_toggled(if self.sets.only { Toggled::True } else { Toggled::False }).on_click(cx.listener(|w, _, _, cx| { w.sets.only = !w.sets.only; cx.notify() })))
            .child(div().text_size(px(12.)).text_color(t.muted).child(format!("{n} of {} · {changed} changed", all().count())))
            .child(button(t, "setResetAll", "Reset all…", Look::Small, true).on_click(cx.listener(|w, _, window, cx| w.reset_all(window, cx))));
        let scroll = self.scroll("settings");
        let map = div().flex_none().w(px(178.)).flex().flex_col().gap(px(2.)).children(show.iter().enumerate().map(|(i, (g, rows))| {
            let s = scroll.clone();
            div().id(("map", i)).role(Role::Link).aria_label(g.name).tab_index(10).flex().justify_between().px(px(8.)).py(px(5.)).rounded(px(7.)).border_1().border_color(transparent_black()).cursor_pointer().text_size(px(13.)).hover(move |d| d.bg(t.hover)).focus_visible(move |d| d.border_color(t.accent))
                .child(g.name).child(div().text_color(t.muted).child(rows.len().to_string())).on_click(cx.listener(move |_, _, _, cx| { s.scroll_to_top_of_item(i); cx.notify() }))
        }));
        let mut body = div();
        if show.is_empty() { body = body.child(card(t).text_color(t.muted).child(if self.sets.only && q.is_empty() { "Every setting has its start value." } else { "No setting has these words." })) }
        for (g, rows) in show {
            let mut c = card(t).mb(px(10.)).py(px(8.)).child(div().flex().items_center().gap(px(8.)).pb(px(2.)).child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(g.name)).child(div().text_size(px(12.)).text_color(t.muted).child(format!("{} setting{}", rows.len(), if rows.len() == 1 { "" } else { "s" }))));
            for r in rows { c = c.child(self.row_view(r, window, cx).border_t_1().border_color(t.line)) }
            body = body.child(c);
        }
        let list = self.page("settings", body, cx);
        div().flex_1().min_h_0().flex().flex_col().gap(px(10.)).child(top).child(div().flex_1().min_h_0().flex().gap(px(12.)).child(map).child(list.min_w_0()))
    }
    /// The word for a value in Ctrl+K.
    pub fn shown(&self, r: &Row) -> String {
        match r.kind {
            Kind::Key => if self.row_value(r.id).is_empty() { "not set" } else { "set" }.into(),
            Kind::Slide(..) => number_text(self.number(r.id), r),
            Kind::Check => if self.get(r) == true { "On" } else { "Off" }.into(),
            Kind::List(_) => self.value_text(r.id),
            Kind::Chain => self.lanes().iter().filter(|l| l.1).filter_map(|l| LANES.iter().find(|x| x.0 == l.0)).map(|l| l.1.split(" —").next().unwrap()).collect::<Vec<_>>().join(" › "),
            _ => self.row_value(r.id).chars().take(60).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{encode, matches};
    use crate::card::height;
    use crate::rows::{all, find};
    /// The old page is the list of what must be here.
    #[test]
    fn every_setting_of_the_old_page_is_here() {
        let page = include_str!("../../../static/index.html");
        let part = &page[page.find("const SET_GROUPS = [").unwrap()..page.find("const SET_ALL = ").unwrap()];
        let old: Vec<(&str, &str)> = part.split("{ el: \"").skip(1).map(|s| {
            let id = s.split('"').next().unwrap();
            (id, s.split_once("k: \"").filter(|(before, _)| before.len() < 40).map_or("", |(_, k)| k.split('"').next().unwrap()))
        }).collect();
        assert_eq!(old.len(), 59);
        for (id, key) in &old {
            let mine = match *id { "__profile" => "profile", "__theme" => "theme", "_chain" => "chain", x => x };
            let r = all().find(|r| r.id == mine).unwrap_or_else(|| panic!("{id} is not in the list"));
            assert_eq!(r.key, *key, "{id}");
        }
        assert_eq!(old.iter().filter(|o| !o.1.is_empty()).count(), 46);
    }
    #[test]
    fn search_and_names() {
        let r = find("gttsLangs").unwrap();
        assert!(matches(r, "AI providers", "quota") && matches(r, "AI providers", "google LANG") && !matches(r, "AI providers", "speed"));
        assert_eq!(super::plain("Google HTTP 400: {\n \"error\": {\n \"code\": 400,\n \"message\": \"API key not valid.\",\n"), "Google HTTP 400: API key not valid.");
        assert_eq!(super::plain("no network"), "no network");
        assert_eq!(encode("Žlté/1 a"), "%C5%BDlt%C3%A9%2F1%20a");
        // overlay.py: 3 rows of 13 points, with a head line of 14.
        assert_eq!(height(3., 23., 14.), 154.);
    }
}
