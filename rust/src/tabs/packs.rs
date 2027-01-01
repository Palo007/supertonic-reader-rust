//! Voices tab: downloads, the offline summarizer and the voices that the user makes.
use crate::{parts::*, rows::find, tabs::{Tab, settings::encode, voices::{Part, plural}}, win::{Id, Win}};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

/// A row of the Voice list that is no voice: "+ Kokoro" or "+ Browse more voices".
pub const PACK_ROW: &str = "__pack__:";
const BROWSE: &str = "__browse__";

#[derive(Default)]
pub struct Mixer { edit: Option<(String, String)>, error: Option<String>, busy: bool, llama: String, llama_new: Option<Value>,
    /// The files of the last download that this window started.
    wants: Vec<String> }

fn names(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() }
fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn n(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(0.) }
fn count(p: &Value) -> usize { p["voice_count"].as_u64().filter(|n| *n > 0).unwrap_or(p["voices"].as_array().map_or(0, |v| v.len() as u64)) as usize }

/// The part of a voice name for a pitch: "~-3", "~+0.5". The server reads only this spelling.
fn pitch_tail(p: f64) -> String { if p == 0. { String::new() } else { format!("~{}{}", if p > 0. { "+" } else { "-" }, p.abs()) } }
fn pitch_words(p: f64) -> String { if p == 0. { String::new() } else { format!("{} st {}", p.abs(), if p > 0. { "higher" } else { "lower" }) } }
#[derive(Clone, PartialEq, Debug)]
struct Recipe { engine: String, a: String, b: String, pct: i64, pitch: f64 }
impl Recipe {
    fn name(&self) -> String { format!("{}:{}{}{}", self.engine, self.a, if self.b.is_empty() { String::new() } else { format!("+{}@{}", self.b, self.pct) }, pitch_tail(self.pitch)) }
    fn label(&self) -> String {
        let who = match (self.b.as_str(), self.pct) { ("", _) => self.a.clone(), (_, 0) if self.pitch != 0. => self.a.clone(), (b, 100) if self.pitch != 0. => b.into(), (b, p) => format!("{} + {b} ({p}%)", self.a) };
        if self.pitch == 0. { who } else { format!("{who}, {}", pitch_words(self.pitch)) }
    }
    fn of(engine: &str, m: &Value) -> Self { Self { engine: engine.into(), a: s(m, "a").into(), b: s(m, "b").into(), pct: m["pct"].as_f64().unwrap_or(0.) as i64, pitch: n(m, "pitch") } }
    fn about(&self) -> String { [if self.b.is_empty() { self.a.clone() } else { format!("{}% {}, {}% {}", 100 - self.pct, self.a, self.pct, self.b) }, pitch_words(self.pitch)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ") }
    fn fault(&self) -> Option<&'static str> {
        if self.a.is_empty() { Some("Choose a voice.") } else if self.a == self.b { Some("Choose two different voices.") } else if self.b.is_empty() && self.pitch == 0. { Some("Move Pitch, or choose a Voice B. One voice without a change is only that voice.") } else { None }
    }
}

impl Win {
    // ---- downloads ------------------------------------------------------------------------

    pub fn down_busy(&self) -> bool { self.sets.assets["busy"] == true }
    fn pack(&self, id: &str) -> Option<&Value> { self.voc.packs["packs"].as_array()?.iter().find(|p| p["id"] == id) }
    /// These files are also the files of the daily app, not a copy for a test.
    fn shared_files(&self) -> bool { std::env::var("USERPROFILE").is_ok_and(|h| s(&self.voc.packs, "cache_root").replace('/', "\\").eq_ignore_ascii_case(&format!("{h}\\.cache\\supertonic3"))) }

    /// "+ Kokoro — 54 voices, 346 MB" and "+ Browse more voices…" at the end of the Voice list.
    pub fn pack_rows(&self) -> Vec<Opt> {
        let off = if self.voc.packs["offline"] == true { ", downloads are off" } else { "" };
        let missing = || self.voc.packs["packs"].as_array().into_iter().flatten().filter(|p| p["state"] != "installed" && count(p) > 0);
        let single = |p: &&Value| p["kind"] != "voice" || p["state"] == "partial";
        let mut out: Vec<Opt> = missing().filter(single).map(|p| (Some(format!("{PACK_ROW}{}", s(p, "id"))), format!("+ {} — {}, {}{}{off}", s(p, "label"), plural(count(p), "voice"), megabytes(n(p, "bytes_total")), if p["state"] == "partial" { ", partly downloaded" } else { "" }))).collect();
        let rest = missing().filter(|p| !single(p)).count();
        if rest > 0 { out.push((Some(format!("{PACK_ROW}{BROWSE}")), format!("+ Browse more voices… — {}{off}", plural(rest, "voice")))) }
        if !out.is_empty() { out.insert(0, (None, "More voices".into())) }
        out
    }
    /// A value from a list. A pack row is no voice: it opens a question and the voice stays.
    pub fn pick(&mut self, which: Id, v: String, window: &mut Window, cx: &mut Context<Self>) {
        match v.strip_prefix(PACK_ROW) {
            Some(BROWSE) => {
                self.row_choose("vShow", "notInstalled".into(), cx);
                self.voc.part = Part::List;
                self.tab_go(Tab::Voices, window, cx);
            }
            Some(p) => self.pack_offer(p, window, cx),
            None => self.choose(which, v, cx),
        }
    }
    pub fn pack_offer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pack(id) else { return self.complain(format!("The server does not know the pack {id}."), cx) };
        let label = s(p, "label").to_string();
        if self.voc.packs["offline"] == true { return self.tell(format!("Downloads are off ({}=1).", s(&self.voc.packs, "offline_env")), cx) }
        let left = (n(p, "bytes_total") - n(p, "bytes_on_disk")).max(0.);
        let text = format!("{}{}. The PC has {} free.", megabytes(left), if count(p) > 0 { format!(", {}", plural(count(p), "voice")) } else { String::new() }, megabytes(n(&self.voc.packs, "free_bytes")));
        let (id, files) = (id.to_string(), names(&p["assets"]));
        self.ask(format!("Download {label}?"), text, "Download", None, window, cx, move |w, _, _, cx| w.down_start(format!("/api/packs/{}/install", encode(&id)), json!({}), files, cx));
    }
    pub fn down_start(&mut self, path: String, body: Value, files: Vec<String>, cx: &mut Context<Self>) {
        self.voc.mix.wants = files;
        self.sets.assets["busy"] = json!(true);
        self.call(cx, move |api| api.post(&path, &body), |w, r, cx| {
            if let Err(e) = r { w.sets.assets["busy"] = json!(false); return w.complain(format!("Download failed: {e}"), cx) }
            w.models_watch(cx);
        });
        cx.notify();
    }
    /// A download ended: new voices, or an error.
    pub fn down_end(&mut self, cx: &mut Context<Self>) {
        // The server keeps the errors of older downloads, and it calls a download that the user stopped failed.
        let wants = std::mem::take(&mut self.voc.mix.wants);
        let bad: Vec<String> = self.sets.assets["assets"].as_array().into_iter().flatten().filter(|a| a["state"] == "failed" && a["error"] != "cancelled" && (wants.is_empty() || wants.iter().any(|w| a["name"] == w.as_str()))).map(|a| format!("{}: {}", s(a, "name"), s(a, "error"))).collect();
        if !bad.is_empty() { self.complain(format!("Download failed. {}", bad.join(" ")), cx) }
        self.voices_load(cx);
    }
    fn pack_remove(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.pack(id) else { return };
        let (label, voices) = (s(p, "label").to_string(), count(p));
        let mut text = format!("This frees {}{}.", megabytes(n(p, "bytes_on_disk")), if voices > 0 { format!(" and takes away {}", plural(voices, "voice")) } else { String::new() });
        let timing = p["engine"] == "aligner";
        if timing { text += " Accurate word timing goes off." }
        if self.shared_files() { text += &format!(" Your daily app loses {} too.", if voices == 1 { "this voice" } else if voices > 1 { "these voices" } else { "it" }) }
        text += " You can download it again later.";
        let id = id.to_string();
        self.ask(format!("Remove {label}?"), text, "Remove", None, window, cx, move |w, _, _, cx| {
            w.call(cx, move |api| api.post(&format!("/api/packs/{}/remove", encode(&id)), &json!({"confirm": true})), move |w, r, cx| {
                match r {
                    Ok(r) => { w.voc.gone = true; if timing { w.row_choose_bool("wordTimingAccurate", false, cx) } w.tell(format!("{label} is removed. {} are free again.", megabytes(n(&r, "freed_bytes"))), cx) }
                    Err(e) => w.complain(format!("Not removed: {e}"), cx),
                }
                w.voices_load(cx);
            });
        });
    }
    /// The download that runs now, with Cancel. All parts of the tab show it.
    pub fn down_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.down_busy() { return None }
        let t = self.theme();
        let now = self.sets.assets["assets"].as_array().into_iter().flatten().find(|a| a["state"] == "downloading");
        let (name, part, about) = now.map_or(("Download starts…".to_string(), 0., String::new()), |a| (s(a, "name").into(), n(a, "fraction"), format!("{} of {}", megabytes(n(a, "done")), megabytes(n(a, "total")))));
        Some(card(t).flex_none().flex().items_center().gap(px(12.)).child(div().min_w_0().truncate().child(name)).child(div().flex_1().min_w(px(80.)).child(progress(t, part))).child(small(t, about).flex_none())
            .child(button(t, "down-cancel", "Cancel", Look::Small, true).on_click(cx.listener(|w, _, _, cx| w.call(cx, |api| api.post("/api/models/cancel", &json!({})), |w, r, cx| { match r { Ok(_) => w.tell("The download stopped. The next one goes on from here.", cx), Err(e) => w.complain(e, cx) } w.models_watch(cx) })))))
    }

    pub fn down_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let p = self.voc.packs.clone();
        let rows: Vec<&Value> = p["packs"].as_array().into_iter().flatten().collect();
        let here = rows.iter().filter(|p| p["state"] == "installed").count();
        let disk: f64 = rows.iter().map(|p| n(p, "bytes_on_disk")).sum();
        let (off, busy) = (p["offline"] == true, self.down_busy());
        let list = rows.iter().filter(|p| p["id"] != "local-llm" && (p["state"] != "missing" || p["kind"] != "voice")).enumerate().map(|(i, p)| {
            let (id, state) = (s(p, "id").to_string(), s(p, "state"));
            let id2 = id.clone();
            let langs = p["languages"].as_array().map_or(0, Vec::len);
            let mut about = vec![match state { "installed" => "installed", "partial" => "partly downloaded", _ => "not installed" }.to_string()];
            let (all, have) = (n(p, "bytes_total"), n(p, "bytes_on_disk"));
            if all > 0. || have > 0. { about.push(if state == "partial" { format!("{} of {}", megabytes(have), megabytes(all)) } else { megabytes(if state == "missing" { all } else { have }) }) }
            if count(p) > 0 { about.push(plural(count(p), "voice")) }
            if langs > 0 { about.push(if langs < 5 { p["languages"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ") } else { plural(langs, "language") }) }
            about.push(format!("licence {}", p["licence"].as_str().unwrap_or("unknown")));
            about.push(match s(p, "last_used") { "" => "never used".into(), d => format!("used {}", crate::tabs::history::when(d)) });
            about.extend(Some(s(p, "notes").to_string()).filter(|x| !x.is_empty()));
            let what = match id.as_str() { "aligner" => "Exact word times (aligner)", _ => s(p, "label") }.to_string();
            div().flex().items_center().gap(px(8.)).py(px(7.)).border_t_1().border_color(t.line)
                .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(what)).child(small(t, about.join(" · "))))
                .when(state != "installed" && !off, |d| d.child(button(t, ("pget", i), if state == "partial" { "Repair…" } else { "Install…" }, Look::Small, !busy).when(!busy, |b| b.on_click(cx.listener(move |w, _, window, cx| w.pack_offer(&id, window, cx))))))
                .when(state != "missing" && p["removable"] != false, |d| d.child(button(t, ("pdel", i), "Remove…", Look::Small, !busy).when(!busy, |b| b.text_color(t.error).on_click(cx.listener(move |w, _, window, cx| w.pack_remove(&id2, window, cx))))))
        }).collect::<Vec<_>>();
        let packs = card(t).flex().flex_col().gap(px(4.)).child(div().font_weight(FontWeight::SEMIBOLD).child("On this PC"))
            .child(small(t, format!("{} · {} of downloads · {} free · {}", plural(here, "pack"), megabytes(disk), megabytes(n(&p, "free_bytes")), s(&p, "cache_root"))))
            .when(off, |d| d.child(div().px(px(10.)).py(px(6.)).rounded(px(8.)).border_1().border_color(t.warn_line).bg(t.warn_bg).text_color(t.warn_fg).child(format!("Downloads are off. Remove {} to allow them.", s(&p, "offline_env")))))
            .children(list)
            .child(div().pt(px(6.)).flex().child(button(t, "pack-more", "+ Browse more voices…", Look::Small, true).on_click(cx.listener(|w, _, window, cx| w.pick("voice", format!("{PACK_ROW}{BROWSE}"), window, cx)))));
        let llm = self.llm_card(window, cx);
        let (head, open) = self.fold("down-files", "Every file", cx);
        let mut files = card(t).flex().flex_col().gap(px(6.)).child(head);
        if open {
            let mut all: Vec<Value> = self.sets.assets["assets"].as_array().cloned().unwrap_or_default();
            all.sort_by_key(|a| (a["present"] != true && a["resumable"] != true && a["state"] != "failed", s(a, "engine").to_string()));
            let len = all.len();
            files = files.child(div().h(px(280.)).child(uniform_list("files", len, move |r, _, _| r.map(|i| {
                let a = &all[i];
                let mut bits = vec![match s(a, "state") { "downloading" => format!("{:.0}%", n(a, "fraction") * 100.), x => x.into() }];
                if a["present"] == true { bits.push(if a["pinned"] == true { "checksum known".into() } else { "no checksum — trusted by size only".into() }); if a["verified"] != true { bits.push("not verified".into()) } } else if a["resumable"] == true { bits.push("a part is here".into()) }
                bits.extend(Some(s(a, "error").to_string()).filter(|x| !x.is_empty()));
                div().h(px(26.)).flex().items_center().gap(px(10.)).text_size(px(12.5)).child(div().w(px(300.)).flex_none().truncate().child(s(a, "name").to_string())).child(div().w(px(70.)).flex_none().text_color(t.muted).child(s(a, "engine").to_string()))
                    .child(div().w(px(70.)).flex_none().text_color(t.muted).child(match n(a, "bytes").max(n(a, "total")) { 0. => "—".into(), b => megabytes(b) })).child(div().min_w_0().truncate().text_color(t.muted).child(bits.join(" · ")))
            }).collect::<Vec<_>>()).size_full()));
        }
        self.page("voices-down", div().flex().flex_col().gap(px(10.)).child(packs).child(llm).child(files), cx)
    }

    /// The model that makes texts shorter on this PC, and the program that runs it.
    fn llm_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let l = self.sets.local.clone();
        let head = card(t).flex().flex_col().gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).child("Offline summarizer")).child(small(t, "This model makes a text shorter on this PC. It is no voice, and the speech does not need it."));
        if l.is_null() { return head.child(small(t, "Reading…")) }
        let (m, v) = (&l["model_info"], &l["llama"]);
        let file = |name: &str| self.sets.assets["assets"].as_array().into_iter().flatten().find(|a| !name.is_empty() && a["name"] == name).cloned().unwrap_or_default();
        let (mf, rf) = (file(s(m, "asset_name")), file(s(v, "asset_name")));
        let can = self.voc.packs["offline"] != true && !self.down_busy();
        let state = if m["exists"] == true { format!("{}, {}{}", if l["running"] == true { "loaded" } else { "on the disk" }, megabytes(n(m, "bytes")), if m["is_pinned_model"] == true { ", the measured model" } else { ", not the measured model" }) } else if m["managed"] == true { format!("not installed, {}", megabytes(n(m, "expected_bytes"))) } else { "the file that you chose is not there any more".into() };
        let get = |id: &'static str, text: String, name: String, cx: &mut Context<Self>| button(t, id, text, Look::Small, can).when(can, |b| b.on_click(cx.listener(move |w, _, _, cx| w.down_start("/api/models/download".into(), json!({"names": [name]}), vec![name.clone()], cx))));
        let part = |a: &Value| if a["resumable"] == true { "Go on with the download" } else { "Download" };
        let mut model = div().flex().flex_wrap().items_center().gap(px(8.)).child(div().flex_1().min_w(px(220.)).child(format!("{}: {state}", m["display_name"].as_str().or(m["name"].as_str()).unwrap_or("Model"))));
        if m["managed"] == true && m["exists"] != true && !mf.is_null() { model = model.child(get("llm-get", format!("{}, {}", part(&mf), megabytes(n(m, "expected_bytes"))), s(m, "asset_name").into(), cx)) }
        if m["managed"] != true { model = model.child(button(t, "llm-back", "Back to the model of the app", Look::Small, true).on_click(cx.listener(|w, _, _, cx| w.model_use(Some(String::new()), cx)))) }
        if self.pack("local-llm").is_some_and(|p| n(p, "bytes_on_disk") > 0.) { let on = !self.down_busy(); model = model.child(button(t, "llm-del", "Remove…", Look::Small, on).when(on, |b| b.text_color(t.error).on_click(cx.listener(|w, _, window, cx| w.pack_remove("local-llm", window, cx))))) }
        let row = find("localModelPath").unwrap();
        let path = div().flex().items_center().gap(px(10.)).child(small(t, "A model file (GGUF) on this PC").flex_none()).child(self.control(row, window, cx).flex_1());
        let tools = self.row_more(row, window, cx);
        let mut about = vec![if v["unpacked"] == true { "installed".to_string() } else if rf["present"] == true { "downloaded, it unpacks at the first use".into() } else { format!("not downloaded, {}", megabytes(n(v, "zip_bytes"))) }];
        if !s(v, "published").is_empty() { about.push(format!("released {}", s(v, "published"))) }
        if v["unpacked"] == true && !s(v, "installed").is_empty() { about.push(format!("here since {}", s(v, "installed"))) }
        about.extend(Some(s(v, "flavour").to_string()).filter(|x| !x.is_empty()));
        let mut run = div().flex().flex_wrap().items_center().gap(px(8.)).child(div().flex_1().min_w(px(220.)).child(format!("llama.cpp {}: {}", s(v, "build"), about.join(" · "))));
        if v["unpacked"] != true && rf["present"] != true && !rf.is_null() { run = run.child(get("llama-get", part(&rf).into(), s(v, "asset_name").into(), cx)) }
        let new = self.voc.mix.llama_new.clone();
        run = run.child(match new {
            Some(i) => button(t, "llama-new", format!("Update to {}…", s(&i, "latest")), Look::Small, can).when(can, |b| b.on_click(cx.listener(move |w, _, window, cx| {
                w.ask(format!("Update llama.cpp to {}?", s(&i, "latest")), format!("{}. The app checks the file. The old version stays, so you can go back.", megabytes(n(&i, "size"))), "Update", None, window, cx, |w, _, _, cx| {
                    w.voc.mix.llama = "The update downloads…".into();
                    w.call(cx, |api| api.post("/api/summarize/local/llama/update", &json!({})), |w, r, cx| {
                        w.voc.mix.llama = match r { Ok(r) if r["updated"] == true => { w.voc.mix.llama_new = None; format!("Now {} (before: {}).", s(&r, "build"), s(&r, "previous")) } Ok(r) => r["reason"].as_str().unwrap_or("Nothing to do.").into(), Err(e) => format!("Not updated: {e}") };
                        w.local_state(cx);
                    });
                });
            }))),
            None => button(t, "llama-check", "Look for an update", Look::Small, true).on_click(cx.listener(|w, _, _, cx| {
                w.voc.mix.llama = "Asking GitHub…".into();
                cx.notify();
                w.call(cx, |api| api.get("/api/summarize/local/llama"), |w, r, cx| {
                    w.voc.mix.llama = match r {
                        Err(e) => format!("GitHub does not answer: {e}"),
                        Ok(r) if !s(&r, "warning").is_empty() => s(&r, "warning").into(),
                        Ok(r) if r["update_available"] == true => { let x = format!("{} is new ({}, {}).", s(&r, "latest"), megabytes(n(&r, "size")), s(&r, "published")); w.voc.mix.llama_new = Some(r); x }
                        Ok(r) => format!("{} is the newest version.", s(&r, "latest")),
                    };
                    cx.notify();
                });
            })),
        });
        head.child(model).child(path).children(tools).child(run.pt(px(6.)).border_t_1().border_color(t.line)).when(!self.voc.mix.llama.is_empty(), |d| d.child(small(t, self.voc.mix.llama.clone())))
    }

    // ---- custom voices --------------------------------------------------------------------

    fn mix_engine(&self) -> String {
        let want = self.local.get("mixEngine").and_then(Value::as_str).unwrap_or("supertonic");
        let has = |e: &&Value| !self.mix_voices(s(e, "id")).is_empty();
        self.engines().filter(has).find(|e| e["id"] == want).or_else(|| self.engines().find(has)).map_or(String::new(), |e| s(e, "id").into())
    }
    /// The voices of an engine that are no mix: (id, label).
    fn mix_voices(&self, engine: &str) -> Vec<(String, String)> {
        self.engines().filter(|e| e["id"] == engine).flat_map(|e| e["voices"].as_array().into_iter().flatten()).filter(|v| !v["mix"]["a"].is_string()).map(|v| (s(v, "id").to_string(), v["label"].as_str().filter(|l| !l.is_empty()).unwrap_or(s(v, "id")).to_string())).collect()
    }
    fn can_blend(&self, engine: &str) -> bool { self.engines().any(|e| e["id"] == engine && e["capabilities"]["can_mix"] == true) && self.mix_voices(engine).len() > 1 }
    fn recipe(&self) -> Recipe {
        let engine = self.mix_engine();
        let voices = self.mix_voices(&engine);
        let kept = |k: &str| self.local.get(k).and_then(Value::as_str);
        let has = |v: &&str| voices.iter().any(|x| x.0 == **v);
        let at = |i: usize| voices.get(i).map_or(String::new(), |v| v.0.clone());
        let a = kept("mixA").filter(has).map_or_else(|| at(0), String::from);
        let b = if !self.can_blend(&engine) { String::new() } else { match kept("mixB") { Some("") => String::new(), Some(v) if has(&v) => v.into(), _ => at(1) } };
        let num = |k: &str, or: f64| self.local.get(k).and_then(Value::as_f64).unwrap_or(or);
        Recipe { pct: if b.is_empty() { 0 } else { num("mixRatio", 50.) as i64 }, engine, a, b, pitch: if self.pitch_works() { num("mixPitch", 0.) } else { 0. } }
    }
    fn pitch_works(&self) -> bool { self.cfg["ffmpeg"]["available"] != false }
    /// The value of a row of the mixer, corrected to what the engine has.
    pub fn mix_value(&self, id: Id) -> String { let r = self.recipe(); match id { "mixEngine" => r.engine, "mixA" => r.a, _ => r.b } }
    pub fn mix_choices(&self, id: Id) -> Vec<Opt> {
        match id {
            "mixEngine" => self.engines().filter(|e| !self.mix_voices(s(e, "id")).is_empty()).map(|e| (Some(s(e, "id").into()), s(e, "label").into())).collect(),
            "mixA" | "mixB" => {
                let none = (id == "mixB").then(|| (Some(String::new()), "None (only pitch)".to_string()));
                none.into_iter().chain(self.mix_voices(&self.mix_engine()).into_iter().map(|v| (Some(v.0), v.1))).collect()
            }
            _ => vec![],
        }
    }
    pub fn mix_save(&mut self, cx: &mut Context<Self>) {
        let r = self.recipe();
        if r.fault().is_some() || self.voc.mix.busy { return }
        let edit = self.voc.mix.edit.clone();
        let mut label = self.field_text("mixLabel", cx).trim().chars().take(60).collect::<String>();
        // A name that the app made follows the new recipe.
        if edit.as_ref().is_some_and(|e| e.1 == label && e.0 != r.name()) { label.clear() }
        if label.is_empty() { label = r.label() }
        self.voc.mix.busy = true;
        let (name, said) = (r.name(), label.clone());
        let renamed = edit.as_ref().filter(|e| e.0 != name).map(|e| (e.0.clone(), name.clone()));
        self.call(cx, move |api| {
            let out = api.post("/api/mixes", &json!({"engine": r.engine, "a": r.a, "b": r.b, "pct": r.pct, "pitch": r.pitch, "label": label}))?;
            if let Some(e) = edit && e.0 != name { api.json("DELETE", &format!("/api/mixes/{}", encode(&e.0)), None).ok(); }
            Ok::<_, String>(out)
        }, move |w, r, cx| {
            w.voc.mix.busy = false;
            match r { Ok(_) => { if let Some((old, new)) = renamed { w.voice_renamed(&old, &new, cx) } (w.voc.mix.edit, w.voc.mix.error) = (None, None); w.field_set("mixLabel", "", cx); w.tell(format!("“{said}” is saved. All Voice boxes have it now."), cx); w.voices_load(cx) } Err(e) => w.voc.mix.error = Some(format!("Not saved: {e}")) }
            cx.notify();
        });
    }
    /// A changed custom voice has a new name. Give it to all that used the old one.
    fn voice_renamed(&mut self, old: &str, new: &str, cx: &mut Context<Self>) {
        if self.voice == old { self.voice = new.into(); self.keep("voice", json!(new), cx) }
        if self.voices.values().any(|v| v == old) {
            for v in self.voices.values_mut() { if v == old { *v = json!(new) } }
            let all = json!(self.voices);
            self.keep("voices", all, cx);
        }
        if self.local.get("lvoice").is_some_and(|v| v == old) { self.keep_local("lvoice", json!(new), cx) }
    }
    fn mix_edit(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(v) = self.find(name).cloned() else { return };
        let r = Recipe::of(name.split(':').next().unwrap_or(""), &v["mix"]);
        for (k, v) in [("mixEngine", json!(r.engine)), ("mixA", json!(r.a)), ("mixB", json!(r.b)), ("mixRatio", json!(r.pct)), ("mixPitch", json!(r.pitch))] { self.local.insert(k.into(), v); }
        self.field_set("mixLabel", s(&v, "label"), cx);
        self.voc.mix.edit = Some((name.into(), r.label()));
        self.voc.mix.error = None;
        cx.notify();
    }
    fn mix_leave(&mut self, cx: &mut Context<Self>) { self.voc.mix.edit = None; self.field_set("mixLabel", "", cx); self.row_choose("mixB", String::new(), cx); self.set_number("mixPitch", 0., cx); cx.notify() }

    pub fn mix_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let r = self.recipe();
        if r.a.is_empty() { return div().flex_1().child(card(t).text_color(t.muted).child("No voices are installed yet. Install one first.")) }
        let (blend, pitch) = (self.can_blend(&r.engine), self.pitch_works());
        let hint = r.label();
        let label = self.text_box("mixLabel", &hint, false, window, cx);
        self.fields["mixLabel"].update(cx, |f, _| f.place = hint.into());
        let fault = r.fault().filter(|_| pitch || !r.b.is_empty());
        let ok = fault.is_none() && (r.pitch != 0. || !r.b.is_empty());
        let name = r.name();
        let playing = self.ear.now.as_ref() == Some(&name);
        let slide = |w: &Self, id: Id, what: &'static str, value: String, on: bool, window: &mut Window, cx: &mut Context<Self>| div().flex_1().flex().flex_col().gap(px(4.)).child(div().flex().justify_between().text_size(px(12.)).text_color(t.muted).child(what).child(div().text_color(t.fg).child(value))).child(div().px(px(8.)).child(w.slider(id, what, on, window, cx)));
        let mix = slide(self, "mixRatio", "Mix", if r.b.is_empty() { format!("100% {}", r.a) } else { format!("{}% {} · {}% {}", 100 - r.pct, r.a, r.pct, r.b) }, !r.b.is_empty(), window, cx);
        let tone = slide(self, "mixPitch", "Pitch", if r.pitch == 0. { "no change".into() } else { pitch_words(r.pitch) }, pitch, window, cx);
        let editing = self.voc.mix.edit.is_some();
        let play = name.clone();
        let make = card(t).flex().flex_col().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(if editing { "Change a custom voice" } else { "Make a voice" })).child(small(t, "Make a voice lower or higher, or mix two Supertonic voices. It becomes a voice like all others: the hotkeys and the long texts can use it too."))
            .child(div().flex().gap(px(10.)).child(self.select("mixEngine", "Engine", true, Some(190.), true, window, cx)).child(self.select("mixA", "Voice A", true, None, true, window, cx)).child(self.select("mixB", "Voice B", true, None, blend, window, cx)))
            .when(!blend, |d| d.child(small(t, "The voices of this engine cannot mix. Move Pitch.")))
            .child(div().flex().gap(px(24.)).child(mix).child(tone))
            .when(!pitch, |d| d.child(small(t, format!("Pitch needs ffmpeg, and it does not work on this PC. {}", s(&self.cfg["ffmpeg"], "detail"))).text_color(t.warn_fg)))
            .child(div().flex().items_center().gap(px(10.)).child(small(t, "Name")).child(label.w(px(260.))).child(small(t, if ok { name.clone() } else { String::new() })))
            .children(self.voc.mix.error.clone().map(|e| div().text_color(t.error).child(e)))
            .child(div().flex().items_center().gap(px(8.)).child(button(t, "mixPreview", if playing { "■ Stop" } else { "▶ Listen" }, Look::Plain, ok).when(ok, |b| b.on_click(cx.listener(move |w, _, _, cx| w.mix_play(&play, cx)))))
                .child(button(t, "mixSave", if editing { "Save changes" } else { "Save voice" }, Look::Main, ok && !self.voc.mix.busy).when(ok, |b| b.on_click(cx.listener(|w, _, _, cx| w.mix_save(cx)))))
                .when(editing, |d| d.child(button(t, "mixCancel", "Cancel", Look::Plain, true).on_click(cx.listener(|w, _, _, cx| w.mix_leave(cx)))))
                .children(fault.map(|f| small(t, f).min_w_0())));
        let own: Vec<(String, String, String)> = self.engines().flat_map(|e| e["voices"].as_array().into_iter().flatten().filter(|v| v["mix"]["a"].is_string()).map(move |v| (s(v, "name").to_string(), s(v, "label").to_string(), format!("{} · {}", s(e, "label"), Recipe::of(s(e, "id"), &v["mix"]).about())))).collect();
        let list = card(t).flex().flex_col().gap(px(4.)).child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Saved custom voices ({})", own.len()))).when(own.is_empty(), |d| d.child(small(t, "None yet.")))
            .children(own.into_iter().enumerate().map(|(i, (name, label, about))| {
                let now = self.voc.mix.edit.as_ref().is_some_and(|e| e.0 == name);
                let playing = self.ear.now.as_ref() == Some(&name);
                let (n1, n2, n3, n4, l) = (name.clone(), name.clone(), name.clone(), name.clone(), label.clone());
                let b = |id: &'static str, text: &'static str| button(t, (id, i), text, Look::Small, true).aria_label(format!("{text}: {label}"));
                div().flex().items_center().gap(px(8.)).px(px(6.)).py(px(7.)).border_t_1().border_color(t.line).when(now, |d| d.bg(t.seg_on))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().truncate().child(label.clone())).child(small(t, about)))
                    .child(b("mplay", if playing { "■ Stop" } else { "▶ Listen" }).on_click(cx.listener(move |w, _, _, cx| w.mix_play(&n1, cx)))).child(b("muse", "Use").on_click(cx.listener(move |w, _, window, cx| w.voice_use(&n2, window, cx)))).child(b("medit", "Edit").on_click(cx.listener(move |w, _, _, cx| w.mix_edit(&n3, cx))))
                    .child(b("mdel", "Delete…").text_color(t.error).on_click(cx.listener(move |w, _, window, cx| {
                        let name = n4.clone();
                        w.ask(format!("Delete “{l}”?"), "Only this entry goes away. A setting that has this voice still speaks with it.", "Delete", None, window, cx, move |w, _, _, cx| {
                            if w.voc.mix.edit.as_ref().is_some_and(|e| e.0 == name) { w.mix_leave(cx) }
                            w.call(cx, move |api| api.json("DELETE", &format!("/api/mixes/{}", encode(&name)), None), |w, r, cx| { if let Err(e) = r { w.complain(format!("Not deleted: {e}"), cx) } w.voices_load(cx) });
                        });
                    })))
            }));
        self.page("voices-own", div().flex().flex_col().gap(px(10.)).child(make).child(list), cx)
    }
    fn mix_play(&mut self, name: &str, cx: &mut Context<Self>) {
        let a = Recipe::of("", &json!({"a": self.recipe().a})).a;
        let engine = name.split(':').next().unwrap_or("").to_string();
        let langs = self.find(name).or_else(|| self.find(&format!("{engine}:{a}"))).map(|v| v["languages"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
        self.voice_play(name, &langs, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::Recipe;
    #[test]
    fn names_of_custom_voices() {
        let r = |a: &str, b: &str, pct, pitch| Recipe { engine: "supertonic".into(), a: a.into(), b: b.into(), pct, pitch };
        assert_eq!(r("M1", "M2", 35, -1.).name(), "supertonic:M1+M2@35~-1");
        assert_eq!(r("M1", "", 0, 2.5).name(), "supertonic:M1~+2.5");
        assert_eq!(r("M1", "M2", 35, -1.).label(), "M1 + M2 (35%), 1 st lower");
        assert_eq!(r("M1", "M2", 100, 2.).label(), "M2, 2 st higher");
        assert!(r("M1", "", 0, 0.).fault().is_some() && r("M1", "M1", 5, 1.).fault().is_some() && r("M1", "", 0, 1.).fault().is_none());
    }
}
