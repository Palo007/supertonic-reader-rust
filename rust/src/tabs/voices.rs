//! The Voices tab: one fast list for all voices, and which of them the Voice boxes show.
use crate::{parts::*, tabs::{Tab, history::chip}, win::{Id, Win}};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Part { #[default] List, Down, Own, Menu }
const PARTS: [(Part, &str); 4] = [(Part::List, "All voices"), (Part::Down, "Downloads"), (Part::Own, "Custom voices"), (Part::Menu, "Voices in the menu")];
/// All rows of the list have this height: only then a list of 2,000 rows is fast.
const HIGH: f32 = 54.;
const CHIPS: usize = 12;
const SAMPLES: [(&str, &str); 3] = [("sk", "Toto je ukážka tohto hlasu."), ("cs", "Toto je ukázka tohoto hlasu."), ("en", "This is a sample of this voice.")];

/// One voice, installed or in the catalogue.
#[derive(Default, Clone)]
pub struct Voice {
    pub name: String,
    pub label: String,
    engine: String,
    pub langs: Vec<String>,
    gender: String,
    khz: f64,
    pub mix: Option<Value>,
    warn: bool,
    lics: Vec<[String; 4]>,
    used: String,
    /// A voice of the catalogue: its state and size.
    pack: Option<(String, f64)>,
    low: String,
}
#[derive(Clone)]
enum Item { Head(String, String, usize, bool), Empty(String, Option<String>), Voice(usize), Licences(usize) }

#[derive(Default)]
pub struct Voices {
    pub part: Part,
    all: Vec<Voice>,
    items: Vec<Item>,
    /// Language, voices in it now, and the count without a filter for the order.
    chips: Vec<(String, usize)>,
    more_langs: usize,
    every_lang: bool,
    pub lang: String,
    find: String,
    lics: HashSet<String>,
    shown: usize,
    total: usize,
    scroll: UniformListScrollHandle,
    pub packs: Value,
    /// A pack was removed just now.
    pub gone: bool,
    pub mix: crate::tabs::packs::Mixer,
}

fn text(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }
fn words(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() }
pub fn plural(n: usize, one: &str) -> String { format!("{n} {one}{}", if n == 1 { "" } else { "s" }) }

/// All voices of the server, then the packs that are not on the disk.
fn collect(cfg: &Value, packs: &Value) -> Vec<Voice> {
    let packs = || packs["packs"].as_array().into_iter().flatten();
    let used: HashMap<&str, &str> = packs().filter_map(|p| Some((p["id"].as_str()?, p["last_used"].as_str().unwrap_or("")))).collect();
    let mut out = vec![];
    for e in cfg["engines"].as_array().into_iter().flatten() {
        let engine = text(e, "id");
        for v in e["voices"].as_array().into_iter().flatten() {
            let (name, id) = (text(v, "name"), text(v, "id"));
            let label = Some(text(v, "label")).filter(|l| !l.is_empty()).unwrap_or(id);
            let l = &v["licences"];
            out.push(Voice {
                low: format!("{name} {label}").to_lowercase(), langs: words(&v["languages"]), gender: text(v, "gender"), khz: v["sample_rate"].as_f64().unwrap_or(0.) / 1000.,
                mix: v["mix"]["a"].is_string().then(|| v["mix"].clone()), warn: v["redistributable"] == false,
                lics: [("App", "app"), ("Runtime", "runtime"), ("Weights", "weights"), ("Voice", "voice")].iter().map(|(n, k)| [n.to_string(), l[*k]["code"].as_str().unwrap_or("unknown").into(), text(&l[*k], "url"), text(&l[*k], "notes")]).collect(),
                used: used.get(name.as_str()).filter(|u| !u.is_empty()).or(used.get(engine.as_str())).unwrap_or(&"").to_string(),
                name, label, engine: engine.clone(), pack: None,
            });
        }
    }
    out.extend(packs().filter(|p| p["kind"] == "voice" && p["state"] != "installed").map(|p| {
        let (id, label) = (text(p, "id"), text(p, "label"));
        let label = if label.is_empty() { id.clone() } else { label };
        Voice { low: format!("{id} {label} {}", words(&p["voices"]).join(" ")).to_lowercase(), langs: words(&p["languages"]), lics: vec![["Voice".into(), p["licence"].as_str().unwrap_or("unknown").into(), String::new(), "The licence is in the voice itself, so it is known after the download.".into()]],
            engine: text(p, "engine"), pack: Some((text(p, "state"), p["bytes_total"].as_f64().unwrap_or(0.))), name: id, label, ..Default::default() }
    }));
    out
}

impl Win {
    pub fn voices_load(&mut self, cx: &mut Context<Self>) {
        self.voices_fresh();
        self.call(cx, |api| Ok::<_, String>((api.get("/api/config")?, api.get("/api/packs")?)), |w, r, cx| match r {
            Ok((cfg, packs)) => {
                (w.cfg, w.voc.packs) = (cfg, packs);
                // The user removed a pack, and the voice in use was in it: take another one, as after a change of the language.
                if std::mem::take(&mut w.voc.gone) && !w.voice.is_empty() && w.find(&w.voice).is_none() {
                    let l = w.eff_lang.clone();
                    w.voice_for(&l);
                    // The switch for the language can be off, or the language is not known.
                    let first = if w.known(&w.voice).is_none() { w.engines().find_map(|e| e["voices"][0]["name"].as_str().map(String::from)) } else { None };
                    if let Some(n) = first { w.voice = n }
                    let v = json!(w.voice);
                    w.keep("voice", v, cx);
                }
                w.voices_fresh();
                cx.notify();
            }
            Err(e) => w.complain(e, cx),
        });
        self.models_watch(cx);
        self.local_state(cx);
    }
    /// Make the rows again: a filter, the order or the voices changed. Not at each picture.
    pub fn voices_fresh(&mut self) {
        let q = self.voc.find.trim().to_lowercase();
        let (engine, show, sort) = (self.row_value("vEngine"), self.row_value("vShow"), self.row_value("vSort"));
        let v = &mut self.voc;
        v.all = collect(&self.cfg, &v.packs);
        let own: HashSet<&str> = self.voices.values().filter_map(Value::as_str).collect();
        let in_show = |x: &Voice| match show.as_str() { "all" => true, "notInstalled" => x.pack.is_some(), _ => x.pack.is_none() };
        let fits = |x: &Voice| (engine.is_empty() || x.engine == engine) && q.split_whitespace().all(|w| x.low.contains(w));
        // The languages keep their places while you type. Only the numbers change.
        let (mut size, mut now): (HashMap<&str, usize>, HashMap<&str, usize>) = Default::default();
        let mut any = 0;
        v.total = 0;
        for x in v.all.iter().filter(|x| in_show(x)) {
            v.total += 1;
            let fit = fits(x);
            any += fit as usize;
            for l in &x.langs { *size.entry(l).or_default() += 1; if fit { *now.entry(l).or_default() += 1 } }
        }
        let mut order: Vec<&str> = size.keys().copied().collect();
        order.sort_by_key(|l| (std::cmp::Reverse(size[l]), *l));
        let first: Vec<&str> = order.iter().enumerate().filter(|(i, l)| v.every_lang || *i < CHIPS || self.voices.contains_key(**l) || v.lang == **l).map(|x| *x.1).collect();
        v.more_langs = order.len() - first.len();
        let mut chips = vec![(String::new(), any)];
        chips.extend(first.iter().map(|l| (l.to_string(), now.get(l).copied().unwrap_or(0))));
        if !v.lang.is_empty() && !size.contains_key(v.lang.as_str()) { chips.push((v.lang.clone(), 0)) }

        let filter = !q.is_empty() || !v.lang.is_empty() || !engine.is_empty();
        let fold = |g: &str| self.local.get("voiceFold").is_some_and(|f| f[g] == true);
        let mut items = vec![];
        v.shown = 0;
        let mut group = |id: &str, title: String, empty: Option<Item>, mut rows: Vec<usize>, items: &mut Vec<Item>| {
            if rows.is_empty() && filter { return }
            v.shown += rows.len();
            let rank = |x: &Voice| if x.name == self.voice { 0 } else if own.contains(x.name.as_str()) { 1 } else { 2 };
            let name = |x: &Voice| (x.label.to_lowercase(), x.name.clone());
            match sort.as_str() {
                "name" => rows.sort_by_cached_key(|i| name(&v.all[*i])),
                "lang" => rows.sort_by_cached_key(|i| (v.all[*i].langs.first().cloned().unwrap_or_default(), name(&v.all[*i]))),
                _ => rows.sort_by_cached_key(|i| { let x = &v.all[*i]; let r = rank(x); (r, std::cmp::Reverse(if r == 2 { x.used.clone() } else { String::new() }), name(x)) }),
            }
            items.push(Item::Head(id.into(), title, rows.len(), !fold(id)));
            if fold(id) { return }
            if rows.is_empty() { items.extend(empty) }
            for i in rows { items.push(Item::Voice(i)); if v.lics.contains(&v.all[i].name) { items.push(Item::Licences(i)) } }
        };
        let of = |ok: &dyn Fn(&Voice) -> bool| -> Vec<usize> { v.all.iter().enumerate().filter(|(_, x)| ok(x) && fits(x) && (v.lang.is_empty() || x.langs.contains(&v.lang))).map(|x| x.0).collect() };
        if show != "notInstalled" {
            for e in self.cfg["engines"].as_array().into_iter().flatten().filter(|e| engine.is_empty() || e["id"] == engine.as_str()) {
                let id = text(e, "id");
                let c = &e["capabilities"];
                let mut about = vec![format!("version {}", e["version"].as_str().unwrap_or("?")), if e["ready"] == true { "ready".into() } else { "not ready".into() }, if e["loaded"] == true { "loaded".into() } else { "not loaded".into() }];
                about.extend(e["backend"].as_str().filter(|b| !b.is_empty()).map(String::from));
                if let (Some(a), Some(b)) = (c["speed_min"].as_f64(), c["speed_max"].as_f64()) { about.push(format!("speed {a}–{b}×")) }
                about.push(match &c["steps"] { Value::Array(s) if s.len() == 2 => format!("quality {}–{}", s[0], s[1]), _ => "no quality steps".into() });
                let pack = v.packs["packs"].as_array().into_iter().flatten().find(|p| p["id"] == id.as_str());
                let empty = match (pack.map(|p| text(p, "state")), id.as_str()) {
                    (Some(s), _) if s != "installed" => Item::Empty("Not on this PC yet.".into(), Some(id.clone())),
                    (_, "piper") => Item::Empty("Nothing installed yet. Set Show to “All, also not installed” and pick a voice.".into(), None),
                    (_, "google" | "gemini") => Item::Empty("No voices yet. This engine needs a key: Settings, AI providers.".into(), None),
                    _ => Item::Empty("Nothing installed yet.".into(), None),
                };
                group(&id, format!("{}|{}", e["label"].as_str().unwrap_or(&id), about.join(" · ")), Some(empty), of(&|x| x.engine == id && x.pack.is_none()), &mut items);
            }
        }
        if show != "installed" { group("catalogue", "Not installed|You can download these voices.".into(), Some(Item::Empty("All voices of the catalogue are on this PC.".into(), None)), of(&|x| x.pack.is_some()), &mut items) }
        (v.chips, v.items) = (chips, items);
    }
    fn voc_again(&mut self, cx: &mut Context<Self>) { self.voices_fresh(); cx.notify() }
    pub fn voc_typed(&mut self, q: String, cx: &mut Context<Self>) { self.voc.find = q; self.voc_top(cx) }
    pub fn voc_top(&mut self, cx: &mut Context<Self>) { self.voc.scroll.scroll_to_item(0, ScrollStrategy::Top); self.voc_again(cx) }
    pub fn voc_counts(&self) -> Value { json!({"shown": self.voc.shown, "total": self.voc.total, "rows": self.voc.items.len(), "chips": self.voc.chips.iter().take(6).collect::<Vec<_>>(), "hidden": self.hide.len(), "hears": self.ear.now}) }

    pub fn voice_use(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if name.starts_with("gemini:") {
            // Only for long texts. A job with its own voice needs its own settings.
            if self.hide.contains(name) { self.voices_hide([name.to_string()], false, cx) }
            self.row_choose_bool("jobInherit", false, cx);
            self.row_choose("lvoice", name.into(), cx);
            return self.tab_go(Tab::Long, window, cx);
        }
        self.choose("voice", name.into(), cx);
        self.tab_go(Tab::Quick, window, cx);
    }
    pub fn voice_play(&mut self, name: &str, langs: &[String], cx: &mut Context<Self>) {
        // A voice of many languages says the sample in the language that you use.
        let speaks = |l: &str| langs.iter().any(|x| x == l);
        let lang = [self.voc.lang.as_str(), self.eff_lang.as_str()].into_iter().find(|l| speaks(l)).map(String::from).or(langs.first().cloned()).unwrap_or("auto".into());
        let say = SAMPLES.iter().find(|s| s.0 == lang).unwrap_or(&SAMPLES[2]).1;
        let body = json!({"text": say, "voice": name, "lang": lang, "total_steps": 8, "speed": 1.0});
        self.hear(name.into(), cx, move |api| api.speak(&body).map(|c| c.wav));
        cx.notify();
    }

    // ---- hidden voices --------------------------------------------------------------------

    pub fn voices_hide(&mut self, names: impl IntoIterator<Item = String>, hide: bool, cx: &mut Context<Self>) {
        for n in names { if hide { self.hide.insert(n); } else { self.hide.remove(&n); } }
        // Forget voices that are gone, but only when their engine has a list at all.
        let (have, engines): (HashSet<String>, HashSet<&str>) = (self.voc.all.iter().filter(|v| v.pack.is_none()).map(|v| v.name.clone()).collect(), self.voc.all.iter().filter(|v| v.pack.is_none()).map(|v| v.engine.as_str()).collect());
        self.hide.retain(|n| have.contains(n) || !engines.contains(n.split(':').next().unwrap_or("")));
        let mut list: Vec<&String> = self.hide.iter().collect();
        list.sort();
        self.keep("hidden_voices", json!(list), cx);
        cx.notify();
    }

    // ---- the page -------------------------------------------------------------------------

    pub fn voices_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let part = self.voc.part;
        let bar = div().flex().flex_none().gap(px(6.)).children(PARTS.into_iter().map(|(p, name)| button(t, name, name, if p == part { Look::On } else { Look::Small }, true).aria_selected(p == part).on_click(cx.listener(move |w, _, _, cx| { w.voc.part = p; cx.notify() }))));
        let body = match part { Part::List => self.voc_list(window, cx), Part::Down => self.down_page(window, cx), Part::Own => self.mix_page(window, cx), Part::Menu => self.voc_menu(cx) };
        div().flex_1().min_h_0().flex().flex_col().gap(px(10.)).child(bar).children(self.down_bar(cx)).child(body)
    }
    fn voc_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let find = self.text_box("voiceSearch", "Name of a voice…", false, window, cx);
        let lang = self.voc.lang.clone();
        let chips = self.voc.chips.clone().into_iter().enumerate().map(|(i, (l, n))| {
            let on = lang == l;
            let live = n > 0 || on;
            let name = if l.is_empty() { "All languages".to_string() } else { l.clone() };
            button(t, ("vlang", i), format!("{name}  {n}"), if on { Look::On } else { Look::Small }, live).h(px(26.)).aria_selected(on).when(live, |b| b.on_click(cx.listener(move |w, _, _, cx| { w.voc.lang = if w.voc.lang == l { String::new() } else { l.clone() }; w.voc_top(cx) })))
        }).collect::<Vec<_>>();
        let (more, every) = (self.voc.more_langs, self.voc.every_lang);
        let more = (more > 0 || every).then(|| button(t, "vlang-more", if every { "Fewer languages".to_string() } else { format!("+ {more} more") }, Look::Small, true).h(px(26.)).on_click(cx.listener(|w, _, _, cx| { w.voc.every_lang = !w.voc.every_lang; w.voc_again(cx) })));
        let filters = card(t).flex_none().flex().flex_col().gap(px(8.))
            .child(div().flex().items_end().gap(px(10.)).child(div().flex_1().min_w(px(140.)).flex().flex_col().gap(px(4.)).child(small(t, "Search")).child(find.h(px(36.))))
                .child(self.select("vEngine", "Engine", true, Some(165.), true, window, cx)).child(self.select("vShow", "Show", true, Some(190.), true, window, cx)).child(self.select("vSort", "Sort", true, Some(140.), true, window, cx)))
            .child(div().id("vlangs").max_h(px(92.)).overflow_y_scroll().flex().flex_wrap().gap(px(5.)).children(chips).children(more))
            .child(small(t, format!("{} of {}", self.voc.shown, plural(self.voc.total, "voice"))));
        let n = self.voc.items.len();
        let scroll = self.voc.scroll.clone();
        let rows = uniform_list("voices", n, cx.processor(move |w, r: std::ops::Range<usize>, _, cx| r.map(|i| w.voc_row(i, cx)).collect::<Vec<_>>())).track_scroll(&scroll).size_full();
        let bar = self.scroll_bar("voices", Roll::Page(scroll.0.borrow().base_handle.clone()), cx);
        div().flex_1().min_h_0().flex().flex_col().gap(px(10.)).child(filters)
            .child(card(t).flex_1().min_h_0().p(px(6.)).relative().child(if n == 0 { div().p(px(14.)).text_color(t.muted).child("No voices match.") } else { div().size_full().pr(px(12.)).child(rows) }).child(bar))
    }
    fn voc_row(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme();
        let Some(item) = self.voc.items.get(i).cloned() else { return div().h(px(HIGH)).into_any_element() };
        let line = div().w_full().h(px(HIGH)).px(px(10.)).flex().items_center().gap(px(8.)).border_b_1().border_color(t.line);
        match item {
            Item::Head(id, title, n, open) => {
                let (name, about) = title.split_once('|').unwrap_or((&title, ""));
                line.id(("vhead", i)).role(Role::Button).aria_label(name.to_string()).aria_expanded(open).tab_index(10).cursor_pointer().focus_visible(move |s| s.bg(t.hover)).bg(t.bg)
                    .child(div().w(px(12.)).text_size(px(10.)).text_color(t.muted).child(if open { "▼" } else { "▶" })).child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name.to_string())).child(chip(t, plural(n, "voice"))).child(div().min_w_0().truncate().text_size(px(12.)).text_color(t.muted).child(about.to_string()))
                    .on_click(cx.listener(move |w, _, _, cx| { let mut f = w.local.get("voiceFold").cloned().unwrap_or(json!({})); f[id.as_str()] = json!(open); w.keep_local("voiceFold", f, cx); w.voc_again(cx) })).into_any_element()
            }
            Item::Empty(s, pack) => line.child(div().text_color(t.muted).child(s)).children(pack.map(|p| button(t, ("vget", i), "Download…", Look::Small, !self.down_busy()).on_click(cx.listener(move |w, _, window, cx| w.pack_offer(&p, window, cx))))).into_any_element(),
            Item::Licences(ix) => {
                let Some(v) = self.voc.all.get(ix) else { return line.into_any_element() };
                line.pl(px(30.)).text_size(px(12.)).child(div().text_color(t.muted).child("Licences")).children(v.lics.iter().enumerate().map(|(n, [what, code, url, notes])| {
                    let c = div().id(("vlic", i * 8 + n)).flex().gap(px(5.)).child(div().text_color(t.muted).child(format!("{what}:")));
                    let c = if url.is_empty() { c.child(code.clone()) } else { let u = url.clone(); c.cursor_pointer().child(div().text_color(t.accent).underline().child(code.clone())).on_click(move |_, _, cx| cx.open_url(&u)) };
                    if notes.is_empty() { c } else { tip(c, t, notes.clone()) }
                })).into_any_element()
            }
            Item::Voice(ix) => {
                let Some(v) = self.voc.all.get(ix) else { return line.into_any_element() };
                let langs = match v.langs.len() { 0 => "all languages".into(), 1..=6 => v.langs.join(", "), n => format!("{n} languages") };
                let mut about = vec![v.name.clone(), langs];
                if !v.gender.is_empty() && v.gender != "unknown" { about.push(v.gender.clone()) }
                if v.khz > 0. { about.push(format!("{} kHz", v.khz)) }
                if let Some((state, size)) = &v.pack { about.push(megabytes(*size)); if state == "partial" { about.push("partly downloaded".into()) } }
                let used: Vec<&str> = self.voices.iter().filter(|(_, n)| **n == v.name.as_str()).map(|x| x.0.as_str()).collect();
                let badge = |s: String, c: Rgba| div().flex_none().px(px(6.)).rounded(px(5.)).bg(t.code).text_size(px(11.)).line_height(px(17.)).text_color(c).child(s);
                let head = div().flex().items_center().gap(px(6.)).child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(v.label.clone()))
                    .when(v.name == self.voice, |d| d.child(badge("in use now".into(), t.ok))).when(v.name != self.voice && !used.is_empty(), |d| d.child(badge(format!("in use for {}", used.join(", ")), t.ok)))
                    .when(v.mix.is_some(), |d| d.child(badge("custom".into(), t.accent)));
                let row = line.child(div().flex_1().min_w_0().flex().flex_col().child(head).child(div().truncate().text_size(px(12.)).line_height(px(17.)).text_color(t.muted).child(about.join(" · "))));
                let (n1, n2, n3, n4) = (v.name.clone(), v.name.clone(), v.name.clone(), v.name.clone());
                let lic = tip(button(t, ("vli", i), if v.warn { "Licences !" } else { "Licences" }, Look::Small, true), t, if v.warn { "Look at the licences before you share the sound: at least one is unknown or custom." } else { "Licences of this voice" })
                    .on_click(cx.listener(move |w, _, _, cx| { if !w.voc.lics.remove(&n1) { w.voc.lics.insert(n1.clone()); } w.voc_again(cx) }));
                if let Some((state, _)) = &v.pack {
                    let off = self.voc.packs["offline"] == true;
                    let live = !off && !self.down_busy();
                    return row.child(lic).child(button(t, ("vget", i), if off { "Downloads are off" } else if state == "partial" { "Repair…" } else { "Install…" }, Look::Small, live).when(live, |b| b.on_click(cx.listener(move |w, _, window, cx| w.pack_offer(&n2, window, cx))))).into_any_element();
                }
                let (hidden, langs, playing) = (self.hide.contains(&v.name), v.langs.clone(), self.ear.now.as_ref() == Some(&v.name));
                row.child(tip(check(t, ("vshow", i), "In the menu", !hidden, true).flex_none().text_size(px(12.)), t, "Off: the Voice boxes do not show this voice. It stays installed.").on_click(cx.listener(move |w, _, _, cx| w.voices_hide([n4.clone()], !hidden, cx))))
                    .child(lic)
                    .child(if v.engine == "gemini" { tip(button(t, ("vplay", i), "No sample", Look::Small, false), t, "Only for Long text. A sample uses one of about 10 free requests of a day.") } else { button(t, ("vplay", i), if playing { "■ Stop" } else { "▶ Sample" }, Look::Small, true).min_w(px(78.)).on_click(cx.listener(move |w, _, _, cx| w.voice_play(&n2, &langs, cx))) })
                    .child(button(t, ("vuse", i), "Use", Look::Small, true).aria_label(format!("Use {}", v.label)).on_click(cx.listener(move |w, _, window, cx| w.voice_use(&n3, window, cx)))).into_any_element()
            }
        }
    }

    /// Which voices the Voice boxes show, by engine and language. One voice: its switch in the list.
    fn voc_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let mut engines: Vec<(String, std::collections::BTreeMap<(bool, String), Vec<String>>)> = vec![];
        for v in self.voc.all.iter().filter(|v| v.pack.is_none()) {
            let many = v.langs.len() != 1;
            if engines.last().is_none_or(|e| e.0 != v.engine) { engines.push((v.engine.clone(), Default::default())) }
            engines.last_mut().unwrap().1.entry((many, if many { "Many languages".into() } else { v.langs[0].clone() })).or_default().push(v.name.clone());
        }
        let on = |l: &[String]| l.iter().filter(|n| !self.hide.contains(*n)).count();
        let total: usize = engines.iter().flat_map(|e| e.1.values()).map(Vec::len).sum();
        let shown: usize = engines.iter().flat_map(|e| e.1.values()).map(|l| on(l)).sum();
        let lang_name = |c: &str| self.cfg["languages"].as_array().into_iter().flatten().find(|l| l["code"] == c).and_then(|l| l["name"].as_str()).unwrap_or(c).to_string();
        let mut id = 0usize;
        let mut turn = |text: String, look: Look, names: Vec<String>, hide: bool| { id += 1; button(t, ("vm", id), text, look, true).h(px(28.)).on_click(cx.listener(move |w, _, _, cx| w.voices_hide(names.clone(), hide, cx))) };
        let not_mine: Vec<String> = self.voc.all.iter().filter(|v| v.pack.is_none() && !v.langs.is_empty() && !v.langs.iter().any(|l| l == "sk" || l == "en")).map(|v| v.name.clone()).collect();
        let every: Vec<String> = self.hide.iter().cloned().collect();
        let mut body = div().flex().flex_col().gap(px(10.)).child(card(t).flex().flex_col().gap(px(8.))
            .child("Hide the voices that you never use. They stay installed, and the list of all voices still shows them.")
            .child(div().flex().items_center().gap(px(6.)).child(turn("Only Slovak + English".into(), Look::Small, not_mine, true)).child(turn("Show all".into(), Look::Small, every, false)).child(small(t, format!("{shown} of {} are in the menu.", plural(total, "voice"))).pl(px(6.)))));
        for (e, groups) in engines {
            let names: Vec<String> = groups.values().flatten().cloned().collect();
            let n = on(&names);
            let label = self.cfg["engines"].as_array().into_iter().flatten().find(|x| x["id"] == e.as_str()).and_then(|x| x["label"].as_str()).unwrap_or(&e).to_string();
            let all = turn(if n > 0 { "Hide all".into() } else { "Show all".into() }, Look::Small, names.clone(), n > 0);
            let groups: Vec<_> = groups.into_iter().map(|((_, l), names)| { let k = on(&names); turn(format!("{}  {k}/{}", lang_name(&l), names.len()), if k == names.len() { Look::On } else { Look::Small }, names, k > 0).when(k == 0, |b| b.text_color(t.muted)) }).collect();
            body = body.child(card(t).flex().flex_col().gap(px(8.)).child(div().flex().items_center().gap(px(10.)).child(div().font_weight(FontWeight::SEMIBOLD).child(label)).child(small(t, format!("{n} of {} shown", names.len()))).child(div().flex_1()).child(all)).child(div().flex().flex_wrap().gap(px(5.)).children(groups)));
        }
        self.page("voices-menu", body, cx)
    }
}

/// The rows of lists on this tab.
pub fn choices(w: &Win, id: Id) -> Vec<Opt> {
    let engines = || w.cfg["engines"].as_array().into_iter().flatten();
    match id {
        "vEngine" => std::iter::once((Some(String::new()), "All engines".to_string())).chain(engines().map(|e| (Some(text(e, "id")), text(e, "label")))).collect(),
        _ => w.mix_choices(id),
    }
}

#[cfg(test)]
mod tests {
    use super::collect;
    use serde_json::json;
    #[test]
    fn installed_voices_first_then_the_catalogue() {
        let cfg = json!({"engines": [{"id": "piper", "voices": [{"name": "piper:a", "id": "a", "label": "A", "languages": ["sk"], "mix": null}, {"name": "piper:a~-2", "id": "a~-2", "label": "", "mix": {"a": "a", "b": "", "pct": 0}}]}]});
        let packs = json!({"packs": [{"id": "piper", "kind": "engine", "state": "missing"}, {"id": "piper:a", "kind": "voice", "state": "installed", "last_used": "2026"}, {"id": "piper:b", "kind": "voice", "state": "missing", "bytes_total": 5, "engine": "piper"}]});
        let v = collect(&cfg, &packs);
        assert_eq!(v.iter().map(|v| (v.name.as_str(), v.label.as_str(), v.mix.is_some(), v.pack.is_some(), v.used.as_str())).collect::<Vec<_>>(), [("piper:a", "A", false, false, "2026"), ("piper:a~-2", "a~-2", true, false, ""), ("piper:b", "piper:b", false, true, "")]);
    }
}
