//! Long text: a file or a long text becomes an MP3. The server does the work part by part.
use crate::{files::file_name, parts::*, win::{Win, lang_name, thousands}};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::{collections::HashSet, path::{Path, PathBuf}, time::Duration};

/// A longer paste does not go into the text box. The box would get slow, and nobody edits a whole book here.
pub const BIG: usize = 50_000;
/// The server takes 2,000,000 characters. A file with more bytes than this cannot be good.
const MAX_FILE: u64 = 16 << 20;

#[derive(Default)]
pub struct Long {
    file: Option<(PathBuf, u64)>,
    big: Option<String>,
    pub jobs: Vec<Value>,
    loaded: bool,
    pub error: Option<String>,
    /// Jobs that the user does not want to see until the next start.
    gone: HashSet<String>,
    poll: Option<Task<()>>,
    pub sending: bool,
    /// The newest request for the list of jobs.
    asked: u64,
    /// Requests of the free Gemini voices today.
    usage: Value,
    usage_poll: Option<Task<()>>,
    /// The close question got a yes.
    pub close: bool,
    /// The self-check acts as if this window started the server.
    pub owns: bool,
}

fn s<'a>(j: &'a Value, k: &str) -> &'a str { j[k].as_str().unwrap_or("") }
pub fn busy(j: &Value) -> bool { matches!(s(j, "status"), "running" | "queued" | "pausing") }
/// A paused job is not here: the user stopped it and wants to go on.
fn failed(j: &Value) -> bool { matches!(s(j, "status"), "error" | "cancelled") && j["has_output"] != true }
fn span(secs: f64) -> String {
    let n = secs.round() as u64;
    if n >= 3600 { format!("{} h {} min", n / 3600, n / 60 % 60) } else if n >= 60 { format!("{} min {} s", n / 60, n % 60) } else { format!("{n} s") }
}
/// "1 / 7 parts · 12 s done · about 2 min 3 s left"
fn line(j: &Value) -> String {
    let n = |k: &str| j[k].as_f64().unwrap_or(0.);
    if s(j, "status") == "done" { return format!("{} of audio · made in {}", span(n("audio_seconds")), span(n("synth_seconds"))) }
    if s(j, "status") == "running" && n("total") > 0. && n("done") >= n("total") { return format!("All {} parts are done. The server makes the MP3 now.", n("total")) }
    let left = j["eta_seconds"].as_f64().filter(|_| s(j, "status") == "running").map(|e| format!(" · about {} left", span(e))).unwrap_or_default();
    format!("{} / {} parts · {} done{left}", n("done"), n("total"), span(n("audio_seconds")))
}
/// The same rule as `download_name` of the server.
fn mp3_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let safe = safe.trim().trim_matches('.');
    format!("{}.mp3", if safe.is_empty() { "audiobook" } else { safe })
}
/// Free Gemini requests: used, left, and what this text needs (`gemQuotaText`).
fn gemini_line(u: &Value, chars: usize, first: &str, fallback: bool) -> String {
    const PER_REQUEST: usize = 7000;
    const PER_MINUTE: usize = 900;
    if let Some(e) = u["error"].as_str() { return e.to_string() }
    let Some(models) = u["models"].as_array() else { return "Free Gemini requests: loading…".into() };
    let limit = u["limit"].as_u64().unwrap_or(0);
    let used = |m: &Value| u["used"][s(m, "id")].as_u64().unwrap_or(0);
    let list: Vec<String> = models.iter().map(|m| format!("{} {} of {limit}", s(m, "label").split(" (").next().unwrap_or(""), used(m))).collect();
    let left: u64 = models.iter().filter(|m| fallback || s(m, "id") == first).map(|m| limit.saturating_sub(used(m))).sum();
    let keys = u["keys"].as_u64().filter(|k| *k > 1).map(|k| format!(" ({k} keys)")).unwrap_or_default();
    let mut out = format!("Free Gemini requests used today{keys}: {}. Left: {left} (about {} min of audio).", list.join(" · "), left as usize * PER_REQUEST / PER_MINUTE);
    if chars > 0 {
        let need = chars.div_ceil(PER_REQUEST);
        out += &format!(" This text needs about {need} request{} ({} min).", if need == 1 { "" } else { "s" }, (chars / PER_MINUTE).max(1));
        if need as u64 > left { out += " That is too much for today. The job will pause. Press Resume after 9:00 tomorrow (Slovak time)." }
    }
    out
}

impl Win {
    fn job_value(&self, long: &'static str, quick: &'static str) -> String {
        let v = if self.on("jobInherit") { self.value(quick) } else { self.value(long) };
        if v.is_empty() { self.value(quick) } else { v }
    }
    fn job_voice(&self) -> String { self.job_value("lvoice", "voice") }

    pub fn long_load(&mut self, cx: &mut Context<Self>) {
        self.long.asked += 1;
        let asked = self.long.asked;
        self.call(cx, |api| api.get("/api/jobs"), move |w, r, cx| {
            // An older answer can come last. It would show a deleted job again.
            if asked != w.long.asked { return }
            match r {
                Ok(mut v) => {
                    let new: Vec<Value> = match v["jobs"].take() { Value::Array(a) => a, _ => vec![] };
                    // Tell when a job ends while the user looks at another tab.
                    if w.tabs.now != super::Tab::Long {
                        for j in &new {
                            if !busy(j) && w.long.jobs.iter().any(|o| o["id"] == j["id"] && busy(o)) {
                                w.tell(if s(j, "status") == "done" { format!("“{}” is ready. It is in Long text.", s(j, "name")) } else { format!("“{}” stopped. Look in Long text.", s(j, "name")) }, cx)
                            }
                        }
                    }
                    (w.long.jobs, w.long.loaded) = (new, true);
                }
                Err(e) => if w.offline.is_none() { w.long.error = Some(e) },
            }
            w.long.poll = w.long.jobs.iter().any(busy).then(|| {
                let pause = if w.tabs.now == super::Tab::Long { 1500 } else { 5000 };
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(pause)).await;
                    this.update(cx, |w, cx| w.long_load(cx)).ok();
                })
            });
            cx.notify();
        });
    }
    pub fn long_open(&mut self, cx: &mut Context<Self>) { self.long.error = None; self.long_load(cx); self.gemini_load(cx) }
    fn gemini_load(&mut self, cx: &mut Context<Self>) {
        self.long.usage_poll = None;
        if self.tabs.now != super::Tab::Long || !self.job_voice().starts_with("gemini:") { return }
        self.call(cx, |api| api.get("/api/gemini-tts/usage").ok(), |w, r, cx| {
            if let Some(u) = r { w.long.usage = u }
            w.long.usage_poll = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                this.update(cx, |w, cx| w.gemini_load(cx)).ok();
            }));
            cx.notify();
        });
    }
    pub fn long_voice(&mut self, cx: &mut Context<Self>) { self.gemini_load(cx) }

    pub fn long_file(&mut self, path: PathBuf, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let size = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() && m.len() <= MAX_FILE => m.len(),
            Ok(m) if m.is_file() => { self.long.error = Some("This file is too big. The most is 2,000,000 characters.".into()); return cx.notify() }
            _ => { self.long.error = Some("Choose one text file.".into()); return cx.notify() }
        };
        if let Some(window) = window { self.field("jname", "My audiobook", false, window, cx); }
        if self.field_text("jname", cx).trim().is_empty() { self.field_set("jname", &path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), cx) }
        (self.long.file, self.long.big, self.long.error) = (Some((path, size)), None, None);
        cx.notify();
    }
    /// A big text from the clipboard. True = taken.
    pub fn long_paste(&mut self, text: String, cx: &mut Context<Self>) -> bool {
        if text.chars().count() <= BIG { return false }
        (self.long.big, self.long.error) = (Some(text), None);
        cx.notify();
        true
    }
    fn long_chars(&self) -> usize {
        match (&self.long.file, &self.long.big) { (Some(f), _) => f.1 as usize, (_, Some(b)) => b.chars().count(), _ => self.area_text("ltext").chars().count() }
    }

    fn job_start(&mut self, cx: &mut Context<Self>) {
        let (file, big) = (self.long.file.clone(), self.long.big.clone());
        let text = big.unwrap_or_else(|| self.area_text("ltext").to_string());
        let (from_file, sent) = (file.is_some(), text.clone());
        if file.is_none() && text.trim().is_empty() { self.long.error = Some("Choose a file or paste a text first.".into()); return cx.notify() }
        let (steps, speed) = if self.on("jobInherit") { (self.num("total_steps", 8.), self.speed) } else { (self.number("lsteps"), self.number("lspeed")) };
        let (lang, voice, name) = (self.job_value("llang", "lang"), self.job_voice(), self.field_text("jname", cx).trim().to_string());
        let auto = lang == "auto";
        (self.long.sending, self.long.error) = (true, None);
        cx.notify();
        self.call(cx, move |api| {
            let bytes = file.as_ref().map(|(p, _)| std::fs::read(p).map_err(|e| format!("The file cannot be read: {e}"))).transpose()?;
            // The server names the job after the file. So the file gets the name from the box.
            let as_file = file.as_ref().map(|(p, _)| if name.is_empty() { file_name(p) } else { format!("{name}.txt") });
            let (steps, speed) = (format!("{steps:.0}"), format!("{speed:.2}"));
            let fields = [("text", if bytes.is_some() { "" } else { &text }), ("name", if name.is_empty() { "Untitled" } else { &name }), ("lang", &lang), ("voice", &voice), ("total_steps", &steps), ("speed", &speed)];
            api.form("/api/jobs", &fields, as_file.as_deref().zip(bytes.as_deref()))
        }, move |w, r, cx| {
            w.long.sending = false;
            match r {
                Ok(j) => {
                    if auto { w.tell(format!("The language of the text is {}.", lang_name(s(&j, "lang"))), cx) }
                    // Take away only what the job has. A text beside a file, or a newer text, stays.
                    if from_file { w.long.file = None }
                    else if w.long.big.take().is_none() && w.area_text("ltext") == sent { w.area_set("ltext", "", cx) }
                    w.field_set("jname", "", cx);
                    w.long_load(cx);
                }
                // The text stays, so nothing is lost.
                Err(e) => w.long.error = Some(format!("The job did not start: {e}")),
            }
            cx.notify();
        });
    }
    fn job_do(&mut self, id: String, action: &'static str, cx: &mut Context<Self>) {
        self.call(cx, move |api| if action == "delete" { api.json("DELETE", &format!("/api/jobs/{id}"), None) } else { api.post(&format!("/api/jobs/{id}/{action}"), &json!({})) }, |w, r, cx| {
            w.long.error = r.err();
            w.long_load(cx);
        });
    }
    /// The server stops with this window. Ask first when a job runs. True = close now.
    pub fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A box that still has the cursor holds a value that is not saved yet.
        for id in self.fields.keys().copied().filter(|id| *id != "localModelPath").collect::<Vec<_>>() { self.box_keep(id, cx) }
        if self.long.close || !(self.owns_server() || self.long.owns) || !self.long.jobs.iter().any(busy) { return true }
        if self.ask.is_none() {
            self.ask("A long text is not finished. Close?", "The speech server stops with this window. The finished parts stay on the disk. Press Resume in Long text next time.", "Close", None, window, cx, |w, _, _, cx| {
                w.long.close = true;
                w.close();
                cx.quit();
            });
        }
        false
    }

    // ---- the page -------------------------------------------------------------------------

    pub fn long_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let label = |text: &'static str| div().text_size(px(12.)).text_color(t.muted).child(text);
        let has = self.long.file.is_some() || self.long.big.is_some();
        let source = match (&self.long.file, &self.long.big) {
            (Some((p, n)), _) => Some((file_name(p), megabytes(*n as f64))),
            (_, Some(b)) => Some(("Pasted text".into(), format!("{} characters", thousands(b.chars().count() as u64)))),
            _ => None,
        };
        let drop = div().id("drop").role(Role::Button).aria_label("Choose a text file").flex().items_center().gap(px(10.)).px(px(14.)).min_h(px(52.)).rounded(px(8.)).border_1().border_dashed().border_color(t.line).bg(t.field)
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(t.accent).bg(t.hover))
            .on_drop(cx.listener(|w, p: &ExternalPaths, window, cx| if let Some(p) = p.paths().first() { w.long_file(p.clone(), Some(window), cx) }));
        let drop = match source {
            Some((name, size)) => drop.child(div().font_weight(FontWeight::SEMIBOLD).min_w_0().child(name)).child(small(t, size)).child(div().flex_1())
                .child(button(t, "dropNo", "Remove", Look::Small, true).on_click(cx.listener(|w, _, _, cx| { (w.long.file, w.long.big) = (None, None); cx.notify() }))),
            None => drop.child("Drop a .txt file here, or click to choose one.").tab_index(10).cursor_pointer().hover(move |s| s.border_color(t.accent)).focus_visible(move |s| s.border_color(t.accent))
                .on_click(cx.listener(|w, _, _, cx| w.open_file("Open", cx, |w, p, cx| w.long_file(p, None, cx)))),
        };
        let inherit = self.on("jobInherit");
        let voice = self.job_voice();
        let mut how = div().flex().flex_col().gap(px(10.)).child(check(t, "jobInherit", "Use my reading settings", inherit, true).on_click(cx.listener(|w, _, _, cx| { let on = !w.on("jobInherit"); w.row_choose_bool("jobInherit", on, cx) })));
        how = if inherit {
            let lang = self.value("lang");
            let lang = if lang == "auto" { "Language: automatic".to_string() } else { lang_name(&lang).to_string() };
            how.child(small(t, format!("{lang} · {} · {:.2}× · quality {:.0}. These are the values of Quick.", self.voice_label(&voice), self.speed, self.num("total_steps", 8.))))
        } else {
            let slide = |id: &'static str, name: &'static str, value: String, w: &Self, cx: &mut Context<Self>| div().flex().flex_col().flex_1().gap(px(2.))
                .child(div().flex().justify_between().text_size(px(12.)).text_color(t.muted).child(name).child(div().text_color(t.fg).child(value))).child(div().px(px(8.)).child(w.slider(id, name, true, window, cx)));
            how.child(div().flex().items_end().gap(px(12.)).child(self.select("llang", "Language", true, Some(160.), true, window, cx)).child(self.select("lvoice", "Voice", true, None, true, window, cx)))
                .child(div().flex().gap(px(20.)).child(slide("lsteps", "Quality", format!("{:.0}", self.number("lsteps")), self, cx)).child(slide("lspeed", "Speed", format!("{:.2}×", self.number("lspeed")), self, cx)))
        };
        if voice.starts_with("gemini:") {
            let fallback = self.on("gemTtsFallback");
            how = how.child(small(t, gemini_line(&self.long.usage, self.long_chars(), &self.row_value("gemTtsModel"), fallback)))
                .child(div().flex().items_end().gap(px(14.)).child(self.select("gemTtsModel", "Gemini model", true, Some(240.), true, window, cx))
                    .child(check(t, "gemTtsFallback", "When it has no more requests today, go on with the other model", fallback, true).mb(px(6.)).on_click(cx.listener(|w, _, _, cx| { let on = !w.on("gemTtsFallback"); w.row_choose_bool("gemTtsFallback", on, cx) }))))
                .child(label("How to read (not necessary)")).child(self.area("gemTtsStyle", "For example: calm, warm voice. Medium speed.", 62., window, cx));
        }
        let ready = !self.long.sending && self.offline.is_none();
        let go = button(t, "start", if self.long.sending { "Sending…" } else { "Start job" }, Look::Main, ready);
        let form = card(t).flex().flex_col().gap(px(10.)).child(label("Text file")).child(drop)
            .when(!has, |d| d.child(label("…or paste the text")).child(self.area("ltext", "Paste a chapter, an article or a whole book.", 150., window, cx)))
            .child(div().flex().flex_col().gap(px(4.)).child(label("Name")).child(self.text_box("jname", "My audiobook", false, window, cx)))
            .child(how)
            .child(div().flex().items_center().gap(px(12.)).child(if ready { go.on_click(cx.listener(|w, _, _, cx| w.job_start(cx))) } else { go })
                .children(self.long.error.clone().map(|e| div().flex_1().min_w_0().text_color(t.error).child(e))))
            .child(small(t, if self.owns_server() { "Quality 4 is good for a long text. The job stops when you close this window. Finished parts stay, and Resume goes on from there." } else { "Quality 4 is good for a long text. Finished parts stay, and Resume goes on from there." }));

        let shown: Vec<Value> = self.long.jobs.iter().filter(|j| !self.long.gone.contains(s(j, "id"))).cloned().collect();
        let (bad, good): (Vec<_>, Vec<_>) = shown.into_iter().partition(failed);
        let mut list = card(t).flex().flex_col().gap(px(10.)).child(label("Jobs"));
        if good.is_empty() && bad.is_empty() { list = list.child(div().text_color(t.muted).child(if self.long.loaded { "No jobs yet." } else { "Loading…" })) }
        list = list.children(good.iter().map(|j| self.job_card(j, cx)).collect::<Vec<_>>());
        if !bad.is_empty() {
            let ids: Vec<String> = bad.iter().map(|j| s(j, "id").to_string()).collect();
            let (head, open) = self.fold("jobsFailed", format!("Failed jobs ({})", bad.len()), cx);
            list = list.child(div().flex().items_center().gap(px(10.)).child(head).child(div().flex_1()).child(button(t, "jobsClean", "Delete all failed", Look::Small, true).text_color(t.error).on_click(cx.listener(move |w, _, window, cx| {
                let ids = ids.clone();
                w.ask(format!("Delete {} failed job{}?", ids.len(), if ids.len() == 1 { "" } else { "s" }), "You cannot get them back.", "Delete", None, window, cx, move |w, _, _, cx| {
                    w.call(cx, move |api| ids.iter().filter_map(|id| api.json("DELETE", &format!("/api/jobs/{id}"), None).err()).collect::<Vec<_>>(), |w, bad, cx| { w.long.error = bad.into_iter().next(); w.long_load(cx) });
                });
            }))));
            if open { list = list.children(bad.iter().map(|j| self.job_card(j, cx)).collect::<Vec<_>>()) }
        }
        self.page("long", div().child(div().flex().flex_col().gap(px(10.)).child(form).child(list)), cx)
    }

    fn job_card(&self, j: &Value, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let (id, name, status) = (s(j, "id").to_string(), s(j, "name").to_string(), s(j, "status"));
        let key = |b: &'static str| ElementId::Name(format!("{b}-{id}").into());
        let (color, word) = match status { "done" => (t.ok, "ready"), "error" => (t.error, "error"), "paused" => (t.warn_fg, "paused"), "pausing" => (t.warn_fg, "pauses…"), "running" => (t.accent, "works"), "queued" => (t.muted, "waits"), o => (t.muted, o) };
        let act = |b: &'static str, text: &'static str, action: &'static str, cx: &mut Context<Self>| { let id = id.clone(); button(t, key(b), text, Look::Small, true).on_click(cx.listener(move |w, _, _, cx| w.job_do(id.clone(), action, cx))) };
        let mut acts = div().flex().flex_wrap().gap(px(8.));
        if matches!(status, "running" | "queued") { acts = acts.child(act("pause", "Pause", "cancel", cx)) }
        if matches!(status, "paused" | "error" | "pausing") { acts = acts.child(act("resume", "Resume", "resume", cx)) }
        if j["has_output"] == true {
            let (id, name) = (id.clone(), name.clone());
            let size = j["output_mb"].as_f64().map(|m| format!(" ({m} MB)")).unwrap_or_default();
            acts = acts.child(button(t, key("save"), format!("Save MP3{size}…"), Look::On, true).on_click(cx.listener(move |w, _, _, cx| {
                let path = format!("/api/jobs/{id}/download");
                w.save_file(&mp3_name(&name), cx, move |api, to: &Path| api.save(&path, to));
            })));
        }
        let (del, gone) = (id.clone(), id.clone());
        let ask = name.clone();
        acts = acts.child(button(t, key("delete"), "Delete", Look::Small, true).text_color(t.error).on_click(cx.listener(move |w, _, window, cx| {
                let id = del.clone();
                w.ask(format!("Delete “{ask}” and its sound?"), "", "Delete", None, window, cx, move |w, _, _, cx| w.job_do(id, "delete", cx));
            })))
            .child(tip(button(t, key("hide"), "Hide", Look::Small, true), t, "Hide this job until the next start. Nothing is deleted.").on_click(cx.listener(move |w, _, _, cx| { w.long.gone.insert(gone.clone()); cx.notify() })));
        let lang = j["detected_lang"].as_str().filter(|l| !l.is_empty()).unwrap_or(s(j, "lang"));
        div().flex().flex_col().gap(px(7.)).p(px(10.)).rounded(px(8.)).border_1().border_color(t.line).bg(t.field)
            .child(div().flex().items_center().gap(px(10.)).child(super::history::chip(t, word.to_string()).text_color(color)).child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child(name)))
            .child(progress(t, j["percent"].as_f64().unwrap_or(0.) / 100.))
            .child(div().flex().flex_wrap().justify_between().gap(px(10.)).child(small(t, line(j))).child(small(t, format!("{} · {} · quality {}", self.voice_label(s(j, "voice")), lang_name(lang), j["total_steps"]))))
            .when(!s(j, "error").is_empty(), |d| d.child(div().text_size(px(13.)).text_color(t.error).child(s(j, "error").to_string())))
            .child(acts)
    }
}

#[cfg(test)]
mod tests {
    use super::{gemini_line, line, mp3_name};
    use serde_json::json;
    #[test]
    fn texts() {
        assert_eq!(mp3_name("Žltý kôň: 1/2."), "Žltý kôň_ 1_2.mp3");
        assert_eq!(mp3_name(" .. "), "audiobook.mp3");
        assert_eq!(line(&json!({"status": "running", "done": 2, "total": 9, "audio_seconds": 61.2, "eta_seconds": 3700})), "2 / 9 parts · 1 min 1 s done · about 1 h 1 min left");
        let u = json!({"limit": 10, "used": {"a": 9}, "keys": 1, "models": [{"id": "a", "label": "A (cheap)"}, {"id": "b", "label": "B"}]});
        let l = gemini_line(&u, 15000, "a", false);
        assert!(l.contains("A 9 of 10 · B 0 of 10. Left: 1 ") && l.contains("needs about 3 requests (16 min)") && l.contains("too much for today"), "{l}");
        assert!(gemini_line(&u, 15000, "a", true).contains("Left: 11 "));
    }
}
