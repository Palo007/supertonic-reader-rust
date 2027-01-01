//! History: the texts that were read, the numbers of what you heard, and two charts.
use crate::{md, parts::*, win::{Win, thousands}};
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, rc::Rc, time::Duration};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::{SystemInformation::GetLocalTime, Time::SystemTimeToTzSpecificLocalTime}};

pub struct Hist {
    pub items: Vec<Value>,
    /// Full texts, asked once.
    full: HashMap<String, Value>,
    /// Open texts: (entry, it is the result).
    open: HashSet<(String, bool)>,
    pub stats: Value,
    pub error: Option<String>,
    list: ListState,
    asked: u64,
    wait: Option<Task<()>>,
    hover: Option<(usize, usize)>,
}
impl Default for Hist {
    fn default() -> Self { Self { items: vec![], full: HashMap::new(), open: HashSet::new(), stats: Value::Null, error: None, list: ListState::new(HEAD, ListAlignment::Top, px(300.)), asked: 0, wait: None, hover: None } }
}
/// Rows of the list before the first entry: the chart card and the search card.
const HEAD: usize = 2;
const PREVIEW: &str = "text_len";

fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
/// The text for a web address.
pub fn url_text(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// Days since 1970 of a date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + d - 1 - 719468
}
fn numbers(ts: &str) -> Option<[i64; 6]> {
    let n: Vec<i64> = ts.get(..19)?.split(['-', 'T', ' ', ':']).filter_map(|p| p.parse().ok()).collect();
    n.try_into().ok()
}
/// Seconds since 1970 of a UTC time.
fn seconds(ts: &str) -> Option<f64> { let [y, m, d, h, mi, s] = numbers(ts)?; Some((days(y, m, d) * 86400 + h * 3600 + mi * 60 + s) as f64) }
/// "2026-12-31T19:18:56+00:00" -> "Today, 20:18"
pub fn when(ts: &str) -> String {
    let Some([y, m, d, h, mi, s]) = numbers(ts) else { return ts.to_string() };
    let utc = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, wHour: h as u16, wMinute: mi as u16, wSecond: s as u16, ..Default::default() };
    let (mut at, mut now) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut at) == 0 { return ts.to_string() } GetLocalTime(&mut now); }
    when_day(&at, &now)
}
fn when_day(at: &SYSTEMTIME, now: &SYSTEMTIME) -> String {
    let n = |t: &SYSTEMTIME| days(t.wYear as i64, t.wMonth as i64, t.wDay as i64);
    let day = match n(now) - n(at) {
        0 => "Today".into(), 1 => "Yesterday".into(),
        _ => format!("{} {}{}", at.wDay, MONTHS[(at.wMonth as usize).clamp(1, 12) - 1], if at.wYear == now.wYear { String::new() } else { format!(" {}", at.wYear) }),
    };
    format!("{day}, {:02}:{:02}", at.wHour, at.wMinute)
}
/// "2026-12-31" -> "31 Dec"
fn day_text(date: &str) -> String {
    let n: Vec<usize> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    match n[..] { [_, m, d] if (1..=12).contains(&m) => format!("{d} {}", MONTHS[m - 1]), _ => date.to_string() }
}
/// "13s", "4m 05s", "1h 02m"
fn long(secs: f64) -> String {
    let n = secs.round() as u64;
    if n < 60 { format!("{n}s") } else if n < 3600 { format!("{}m {:02}s", n / 60, n % 60) } else { format!("{}h {:02}m", n / 3600, n / 60 % 60) }
}
/// "13s", "4m", "1h 2m"
fn minutes(m: f64) -> String {
    let n = (m * 60.).round() as u64;
    if n < 60 { return format!("{n}s") }
    let m = (n as f64 / 60.).round() as u64;
    if m < 60 { format!("{m}m") } else { format!("{}h {}m", m / 60, m % 60) }
}
fn lane(a: &str) -> String {
    match a { "nim" => "NIM", "google" => "Gemini", "openrouter" => "OpenRouter", "local" => "Local model", "chain" => "Ordered fallback", "lsa" => "LSA", "lex-rank" | "lexrank" => "LexRank", "text-rank" | "textrank" | "text_rank" => "TextRank", "luhn" => "Luhn",
        "edmundson" => "Edmundson", "sum-basic" | "sumbasic" => "SumBasic", "kl" | "kl-sum" => "KL-Sum", "reduction" => "Reduction", _ => a }.to_string()
}

pub fn chip(t: Theme, text: impl Into<SharedString>) -> Div {
    div().flex_none().px(px(8.)).h(px(20.)).rounded_full().border_1().border_color(t.line).bg(t.field).text_size(px(11.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(t.muted).whitespace_nowrap().child(text.into())
}

/// A text of the history. Rich = the editor wrote it, so its marks are formatting. The words are always plain text, never commands.
fn body(t: Theme, id: &str, text: &str, rich: bool) -> Div {
    let d = div().flex().flex_col().text_size(px(13.5)).line_height(px(21.));
    if !rich { return d.child(StyledText::new(text.to_string())) }
    d.children(text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()).map(|(n, l)| {
        let (kind, from) = md::line_kind(l);
        let line = &l[from..];
        let (mut out, mut looks, mut links) = (String::new(), vec![], vec![]);
        for r in md::inline(line) {
            let at = out.len();
            out.push_str(&line[r.raw]);
            let at = at..out.len();
            if let Some(h) = r.look.href.filter(|h| md::is_web(h)) { links.push((at.clone(), h)); looks.push((at, HighlightStyle { color: Some(t.accent.into()), underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }), ..Default::default() })) }
            else if r.look.bold || r.look.italic || r.look.code { looks.push((at, HighlightStyle { font_weight: r.look.bold.then_some(FontWeight::BOLD), font_style: r.look.italic.then_some(FontStyle::Italic), background_color: r.look.code.then_some(t.code.into()), ..Default::default() })) }
        }
        let styled = StyledText::new(out).with_highlights(looks);
        let (at, to): (Vec<_>, Vec<_>) = links.into_iter().unzip();
        let one = InteractiveText::new(SharedString::from(format!("{id}-{n}")), styled).on_click(at, move |i, _, cx| cx.open_url(&to[i]));
        let p = div().py(px(3.));
        match kind {
            md::Kind::Heading(_) => p.pt(px(8.)).font_weight(FontWeight::BOLD).text_size(px(16.)).child(one),
            md::Kind::Item => p.pl(px(8.)).flex().gap(px(8.)).child("•").child(div().flex_1().min_w_0().child(one)),
            md::Kind::Quote => p.pl(px(10.)).border_l_3().border_color(t.line).child(one),
            md::Kind::Para => p.child(one),
        }
    }))
}

impl Win {
    pub fn hist_load(&mut self, cx: &mut Context<Self>) {
        let mut path = "/api/history?limit=200".to_string();
        let (origin, find) = (self.row_value("histOrigin"), self.field_text("histSearch", cx));
        if !origin.is_empty() { path += &format!("&origin={origin}") }
        let find: String = find.trim().chars().take(200).collect();
        if !find.is_empty() { path += &format!("&q={}", url_text(&find)) }
        self.hist.asked += 1;
        let asked = self.hist.asked;
        self.call(cx, move |api| api.get(&path), move |w, r, cx| {
            if w.hist.asked != asked { return }
            let old = w.hist.items.len();
            (w.hist.items, w.hist.error) = match r {
                Ok(mut v) => (match v["items"].take() { Value::Array(a) => a, _ => vec![] }, None),
                Err(e) => (vec![], Some(format!("History unavailable: {e}"))),
            };
            w.hist.list.splice(HEAD..HEAD + old, w.hist.items.len());
            cx.notify();
        });
        self.stats_load(cx);
    }
    pub fn stats_load(&mut self, cx: &mut Context<Self>) {
        let days = self.row_value("listenDays");
        let asked = days.clone();
        self.call(cx, move |api| api.get(&format!("/api/history/stats?days={days}")), move |w, r, cx| {
            if w.row_value("listenDays") != asked { return }
            w.hist.stats = r.unwrap_or_else(|e| json!({"reason": format!("Listening stats unavailable: {e}")}));
            w.hist.hover = None;
            w.hist.list.remeasure_items(0..1);
            cx.notify();
        });
    }
    pub fn hist_search(&mut self, cx: &mut Context<Self>) {
        self.hist.wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            this.update(cx, |w, cx| w.hist_load(cx)).ok();
        }));
    }
    /// The full text of an entry, then `then`.
    fn hist_full(&mut self, id: String, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, Value, &mut Context<Self>) + 'static) {
        if let Some(v) = self.hist.full.get(&id) { let v = v.clone(); return then(self, v, cx) }
        let path = format!("/api/history/{}", url_text(&id));
        self.call(cx, move |api| api.get(&path), move |w, r, cx| match r {
            Ok(v) => { w.hist.full.insert(id, v.clone()); then(w, v, cx) }
            Err(e) => w.tell(format!("The full text cannot be loaded: {e}"), cx),
        });
    }
    pub fn hist_play(&mut self, it: &Value, result: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() { return self.tell("Supertonic still works on the last text. Try again in a moment.", cx) }
        let it = it.clone();
        // A replay of a replay points at the first entry.
        let first = it["replay_of"].as_str().filter(|r| !r.is_empty());
        let log = json!({"origin": "web", "action": "replay", "algorithm": "", "text": "", "lang": it["lang"], "replay_of": first.unwrap_or(s(&it, "id")),
            "replay_field": if first.is_some() { it["replay_field"].as_str().unwrap_or("text") } else if result { "result" } else { "text" }});
        let half = if result || s(&it, "replay_field") == "result" { "Result" } else { "Original" };
        let from = format!("From History · {half} · {}", when(it["replay_ts"].as_str().unwrap_or(s(&it, "ts"))));
        self.tab_go(super::Tab::Quick, window, cx);
        window.focus(&self.at_reader, cx);
        self.hist_full(s(&it, "id").to_string(), cx, move |w, full, cx| {
            let text = s(&full, if result { "result_text" } else { "text" }).to_string();
            if text.trim().is_empty() { return w.tell("That entry has no text to read.", cx) }
            w.read_text(text, false, Some(log), s(&it, "lang").to_string(), Some(from), cx);
        });
    }
    fn hist_delete(&mut self, id: String, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.json("DELETE", &format!("/api/history/{}", url_text(&id)), None), |w, r, cx| {
            if let Err(e) = r { w.tell(format!("Delete failed: {e}"), cx) }
            w.hist_load(cx);
        });
    }
    fn hist_prune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let days: u64 = self.row_value("histDays").parse().unwrap_or(30);
        self.ask("Delete old history?", format!("All entries older than {} go away. You cannot get them back.", self.value_text("histDays")), "Delete", None, window, cx, move |w, _, _, cx| {
            w.call(cx, move |api| api.post("/api/history/prune", &json!({"days": days})), move |w, r, cx| {
                w.tell(match r {
                    Ok(v) => match v["deleted"].as_u64().unwrap_or(0) { 0 => format!("No entries older than {days} days."), 1 => "Deleted 1 entry.".into(), n => format!("Deleted {n} entries.") },
                    Err(e) => format!("Delete failed: {e}"),
                }, cx);
                w.hist_load(cx);
            });
        });
    }

    // ---- the page -------------------------------------------------------------------------

    pub fn hist_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.field("histSearch", "Search text…", false, window, cx);
        let roll = Roll::List(self.hist.list.clone());
        let rows = list(self.hist.list.clone(), cx.processor(|w, ix, window, cx| div().pb(px(10.)).pr(px(14.)).child(match ix { 0 => w.listen_card(cx).into_any_element(), 1 => w.hist_head(window, cx).into_any_element(), _ => w.hist_card(ix - HEAD, cx).into_any_element() }).into_any_element())).size_full();
        div().relative().flex_1().min_h_0().child(rows).child(self.scroll_bar("hist", roll, cx))
    }
    fn hist_head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let (n, rich) = (self.hist.items.len(), self.on("histRich"));
        let filtered = !self.field_text("histSearch", cx).trim().is_empty() || !self.row_value("histOrigin").is_empty();
        let count = match n { 0 if self.hist.error.is_some() => String::new(), 0 if filtered => "No entries match.".into(), 0 => "No history yet.".into(), 1 => "1 entry".into(), 200 => "The newest 200 entries".into(), n => format!("{n} entries") };
        let find = self.text_box("histSearch", "Search text…", false, window, cx);
        card(t).flex().flex_col().gap(px(10.))
            .child(div().flex().items_end().gap(px(12.)).child(div().flex_1().flex().flex_col().gap(px(4.)).child(small(t, "Search")).child(find.h(px(36.)))).child(self.select("histOrigin", "Origin", true, Some(150.), true, window, cx)))
            .child(div().flex().flex_wrap().items_center().gap(px(8.))
                .child(check(t, "histRich", "Rich text", rich, true).on_click(cx.listener(|w, _, _, cx| { let v = !w.on("histRich"); w.row_choose_bool("histRich", v, cx); w.hist.list.remeasure() })))
                .child(div().flex_1())
                .child(small(t, "Delete entries older than")).child(self.select("histDays", "Delete entries older than", false, Some(120.), true, window, cx))
                .child(button(t, "histPrune", "Delete", Look::Plain, true).text_color(t.error).on_click(cx.listener(|w, _, window, cx| w.hist_prune(window, cx)))))
            .child(small(t, count)).children(self.hist.error.clone().map(|e| div().text_color(t.error).child(e)))
    }
    fn hist_card(&mut self, ix: usize, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let Some(it) = self.hist.items.get(ix).cloned() else { return div() };
        let (id, key, action) = (s(&it, "id").to_string(), s(&it, "origin") == "key", s(&it, "action").to_string());
        let summary = action == "summarize";
        let edge = if key { t.accent } else { t.ok };
        let mut head = div().flex().flex_wrap().items_center().gap(px(6.))
            .child(chip(t, if key { "Hotkey" } else { "Web" }).text_color(edge).border_color(edge))
            .child(chip(t, match action.as_str() { "speak" => "Speak".to_string(), "summarize" => "Summary".into(), "replay" => "Replay".into(), a => a.into() }).text_color(t.fg));
        if summary {
            let fell = match s(&it, "outcome") { "fallback-lsa" => " → LSA", "raw" => " → not summarized", _ => "" };
            let c = chip(t, format!("{}{fell}", lane(&s(&it, "algorithm").to_lowercase())));
            head = head.child(if fell.is_empty() { c } else { c.text_color(t.warn_fg).border_color(t.warn_line).bg(t.warn_bg) });
            if !s(&it, "model").is_empty() { head = head.child(chip(t, s(&it, "model").to_string())) }
            if !matches!(s(&it, "prompt_slot"), "" | "—" | "-") { head = head.child(chip(t, s(&it, "prompt_slot").to_string())) }
            if let (Some(was), Some(now)) = (it[PREVIEW].as_f64(), it["result_len"].as_f64()) && now < was { head = head.child(chip(t, format!("−{:.0}%", 100. - now / was * 100.))) }
        }
        if !s(&it, "lang").is_empty() { head = head.child(chip(t, s(&it, "lang").to_uppercase())) }
        let p = &it["playback"];
        if let Some(heard) = p["heard_seconds"].as_f64().filter(|h| *h > 0.) {
            let mut facts = vec![format!("{:.2}×", p["speed"].as_f64().unwrap_or(1.)), long(heard)];
            if let Some(w) = p["wpm"].as_f64().filter(|w| *w > 0.) { facts.push(format!("{w:.0} wpm")) }
            if let Some(n) = p["segments_total"].as_u64().filter(|n| *n > 0) { facts.push(format!("{}/{n}", p["segments_played"].as_u64().unwrap_or(0))) }
            head = head.children(facts.into_iter().map(|f| chip(t, f).text_color(t.fg).border_dashed()));
        }
        let gone = id.clone();
        head = head.child(div().flex_1()).child(small(t, when(s(&it, "ts"))))
            .child(button(t, ("hist-del", ix), "×", Look::Small, true).aria_label("Delete entry").text_color(t.error).on_click(cx.listener(move |w, _, _, cx| w.hist_delete(gone.clone(), cx))));
        let differs = !s(&it, "result_text").is_empty() && (it["result_text"] != it["text"] || it["result_len"] != it[PREVIEW]);
        let replay = action == "replay";
        let play = |name: &'static str, result: bool, cx: &mut Context<Self>| { let it = it.clone(); button(t, (if result { "hist-res" } else { "hist-org" }, ix), format!("▶ Play {name}"), Look::Small, true).on_click(cx.listener(move |w, _, window, cx| w.hist_play(&it, result, window, cx))) };
        let mut out = div().relative().overflow_hidden().pl(px(18.)).pr(px(14.)).py(px(11.)).rounded(px(10.)).border_1().border_color(t.line).bg(t.card).child(div().absolute().left(px(6.)).top(px(12.)).bottom(px(12.)).w(px(3.)).rounded_full().bg(edge)).flex().flex_col().gap(px(8.)).child(head);
        if replay {
            let from = s(&it, "replay_ts");
            out = out.child(small(t, if from.is_empty() { "Listened again — the entry it pointed at is gone".into() } else { format!("Listened again — the text belongs to the entry from {}", when(from)) }));
        }
        if !s(&it, "warning").is_empty() { out = out.child(div().px(px(10.)).py(px(6.)).rounded(px(8.)).border_1().border_color(t.warn_line).bg(t.warn_bg).text_color(t.warn_fg).text_size(px(12.)).child(format!("⚠ {}", s(&it, "warning")))) }
        out = out.child(div().flex().gap(px(6.)).child(play(if replay { "again" } else { "original" }, false, cx)).when(differs, |d| d.child(play("result", true, cx))));
        for result in [false, true] {
            if result && !differs { continue }
            let (name, field, len) = if result { ("Result text", "result_text", "result_len") } else { ("Original text", "text", PREVIEW) };
            let open = self.hist.open.contains(&(id.clone(), result));
            let short = s(&it, field);
            let (have, all) = (short.chars().count() as u64, it[len].as_u64().unwrap_or(0));
            let more = all > have;
            let full = self.hist.full.get(&id).map(|f| s(f, field));
            let title = if more && full.is_none() { format!("{name} ({have} of {all} characters)") } else { name.to_string() };
            let me = id.clone();
            out = out.child(div().id((if result { "hist-r" } else { "hist-o" }, ix)).role(Role::Button).aria_label(title.clone()).aria_expanded(open).tab_index(10).rounded(px(6.)).border_1().border_color(transparent_black()).focus_visible(move |s| s.border_color(t.accent)).cursor_pointer().text_size(px(13.)).text_color(t.muted)
                .flex().gap(px(8.)).child(div().flex_none().child(format!("{} {title}", if open { "▼" } else { "▶" })))
                // A closed text shows how it starts.
                .when(!open, |d| d.child(div().flex_1().min_w_0().truncate().text_color(t.fg).child(short.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).collect::<String>())))
                .on_click(cx.listener(move |w, _, _, cx| {
                    let k = (me.clone(), result);
                    if !w.hist.open.remove(&k) { w.hist.open.insert(k); if more { w.hist_full(me.clone(), cx, |_, _, cx| cx.notify()) } }
                    cx.notify();
                })));
            // Only a text of the editor has formatting. A text from the clipboard stays as it is.
            if open { out = out.child(div().pl(px(14.)).child(body(t, &format!("{id}-{result}"), full.unwrap_or(short), self.on("histRich") && !key && !result))) }
        }
        out
    }

    // ---- listening ------------------------------------------------------------------------

    /// The four numbers above the charts.
    pub fn tiles(&self) -> Vec<(String, &'static str)> {
        let n = &self.hist.stats["totals"];
        let reads = n["reads"].as_u64().unwrap_or(0);
        if reads == 0 { return vec![] }
        vec![(minutes(n["minutes"].as_f64().unwrap_or(0.)), "HEARD"), (reads.to_string(), if reads == 1 { "READ" } else { "READS" }), (thousands(n["words"].as_u64().unwrap_or(0)), "WORDS"), (format!("{:.0}%", n["finish_rate"].as_f64().unwrap_or(0.) * 100.), "FINISHED")]
    }
    /// One line of the number table: day, reads, minutes, words a minute, speed, finished.
    pub fn daily(&self) -> Vec<[String; 6]> {
        self.hist.stats["daily"].as_array().into_iter().flatten().rev().map(|d| { let f = |k: &str| d[k].as_f64().unwrap_or(0.);
            [day_text(s(d, "date")), f("reads").to_string(), format!("{:.1}", f("minutes")), f("wpm").to_string(), format!("{:.2}×", f("avg_speed")), format!("{:.0}%", f("finish_rate") * 100.)] }).collect()
    }
    fn listen_card(&mut self, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let st = &self.hist.stats;
        let days = self.value_text("listenDays");
        let ranges = div().flex().items_center().gap(px(5.)).child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("Listening")).children(self.options("listenDays").into_iter().map(|(v, name)| {
            let v = v.unwrap();
            button(t, SharedString::from(format!("days-{v}")), name.clone(), if name == days { Look::On } else { Look::Small }, true).on_click(cx.listener(move |w, _, _, cx| w.choose("listenDays", v.clone(), cx)))
        }));
        let mut out = card(t).flex().flex_col().gap(px(10.)).child(ranges);
        let tiles = self.tiles();
        if tiles.is_empty() { return out.child(div().text_color(t.muted).child(st["reason"].as_str().unwrap_or("Loading…").to_string())) }
        out = out.child(div().flex().flex_wrap().gap(px(26.)).children(tiles.into_iter().map(|(n, name)| div().min_w(px(84.)).child(div().text_size(px(26.)).line_height(px(32.)).font_weight(FontWeight::SEMIBOLD).child(n)).child(small(t, name)))));
        let tr = &st["trend"];
        if tr.is_object() {
            let f = |k: &str| tr[k].as_f64().unwrap_or(0.);
            let pct = if f("wpm_early") > 0. { ((f("wpm_late") - f("wpm_early")) / f("wpm_early") * 100.).round() } else { 0. };
            let first = if pct == 0. { "No change".to_string() } else { format!("{:.0}% {}", pct.abs(), if pct > 0. { "faster" } else { "slower" }) };
            let rest = format!(" — you took in {} words a minute over your first {} measured reads, and {} over the last {}. The speed you asked for went {:.2}× to {:.2}×.", tr["wpm_early"], tr["window_reads"], tr["wpm_late"], tr["window_reads"], f("speed_early"), f("speed_late"));
            out = out.child(div().child(StyledText::new(format!("{first}{rest}")).with_highlights([(0..first.len(), HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() })])));
        } else if !s(st, "reason").is_empty() { out = out.child(small(t, s(st, "reason").to_string())) }
        let reads: Vec<Value> = st["reads"].as_array().cloned().unwrap_or_default();
        for (n, title, key, unit, color) in [(0, "WORDS PER MINUTE TAKEN IN", "wpm", "wpm", t.accent), (1, "SPEED YOU ASKED FOR", "speed", "×", t.ok)] {
            let points: Vec<Dot> = reads.iter().filter_map(|r| Some(Dot { x: seconds(s(r, "ts"))?, y: r[key].as_f64()?, day: day_text(s(r, "date")),
                note: format!("{} · {} · {}", day_text(s(r, "date")), minutes(r["heard_seconds"].as_f64().unwrap_or(0.) / 60.), if r["finished"] == true { "finished" } else { "stopped early" }) })).collect();
            out = out.child(self.chart(n, title, points, unit, color, cx));
        }
        let (row, open) = self.fold("listenTable", "Show the numbers", cx);
        out = out.child(row);
        if open {
            let line = |cells: [String; 6], head: bool| div().flex().border_b_1().border_color(t.line).py(px(3.)).text_size(px(12.)).when(head, |d| d.text_color(t.muted).font_weight(FontWeight::SEMIBOLD)).children(cells.into_iter().enumerate().map(|(i, c)| div().flex_1().when(i > 0, |d| d.text_right()).child(c)));
            out = out.child(div().child(line(["Day", "Reads", "Minutes", "Words/min", "Speed", "Finished"].map(String::from), true)).children(self.daily().into_iter().map(|c| line(c, false))));
        }
        out
    }

    /// One line, one measure. The last value has a number; the mouse shows the others.
    fn chart(&self, n: usize, title: &'static str, points: Vec<Dot>, unit: &'static str, color: Rgba, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let out = div().flex().flex_col().gap(px(2.)).child(small(t, title).font_weight(FontWeight::SEMIBOLD));
        if points.len() < 2 { return out.child(div().text_color(t.muted).child("Two measured reads are needed before a line means anything.")) }
        let text = move |v: f64| if unit == "×" { format!("{v:.2}") } else { format!("{v:.0}") };
        let ends = |f: fn(&Dot) -> f64| points.iter().map(f).fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let ((x0, x1), (mut y0, mut y1)) = (ends(|p| p.x), ends(|p| p.y));
        if y1 - y0 < 1e-9 { (y0, y1) = (y0 - 1., y1 + 1.) }
        let grid = [y0, (y0 + y1) / 2., y1];
        let pad = (y1 - y0) * 0.12;
        (y0, y1) = (y0 - pad, y1 + pad);
        let hover = self.hist.hover.filter(|h| h.0 == n && h.1 < points.len()).map(|h| h.1);
        let points = Rc::new(points);
        let (first, last) = (points[0].clone(), points[points.len() - 1].clone());
        let label = format!("{title}: {} reads, from {} to {} {unit}", points.len(), text(first.y), text(last.y));
        // Places inside the picture.
        const LEFT: Pixels = px(46.);
        const SIDES: Pixels = px(92.);
        let at_x = move |b: Bounds<Pixels>, x: f64| b.left() + LEFT + (b.size.width - SIDES) * if x1 > x0 { ((x - x0) / (x1 - x0)) as f32 } else { 0. };
        let at_y = move |b: Bounds<Pixels>, y: f64| b.top() + px(8.) + (b.size.height - px(30.)) * (1. - (y - y0) / (y1 - y0)) as f32;
        let (pts, me) = (points.clone(), cx.entity().downgrade());
        let picture = canvas(|_, _, _| {}, move |b, _, window, cx| {
            let write = |s: String, x: Pixels, y: Pixels, right: bool, c: Rgba, window: &mut Window, cx: &mut App| {
                let run = TextRun { len: s.len(), font: font("Segoe UI"), color: c.into(), background_color: None, underline: None, strikethrough: None };
                let l = window.text_system().shape_line(s.into(), px(11.), &[run], None);
                l.paint(point(if right { x - l.width() } else { x }, y), px(14.), TextAlign::Left, None, window, cx).ok();
            };
            for (i, v) in grid.iter().enumerate() {
                let y = at_y(b, *v);
                window.paint_quad(fill(Bounds::new(point(b.left() + LEFT, y), size(b.size.width - SIDES, px(1.))), t.line));
                if i != 1 { write(text(*v), b.left() + LEFT - px(6.), y - px(7.), true, t.muted, window, cx) }
            }
            let place = |d: &Dot| point(at_x(b, d.x), at_y(b, d.y));
            let mut p = PathBuilder::stroke(px(2.));
            p.move_to(place(&pts[0]));
            for d in &pts[1..] { p.line_to(place(d)) }
            if let Ok(p) = p.build() { window.paint_path(p, color) }
            if let Some(h) = hover { window.paint_quad(fill(Bounds::new(point(at_x(b, pts[h].x), b.top() + px(8.)), size(px(1.), b.size.height - px(30.))), t.muted)) }
            for d in std::iter::once(&pts[pts.len() - 1]).chain(hover.map(|h| &pts[h])) {
                let c = place(d);
                for (r, col) in [(6., t.card), (4., color)] { window.paint_quad(fill(Bounds::centered_at(c, size(px(2. * r), px(2. * r))), col).corner_radii(px(r))) }
            }
            let end = place(&pts[pts.len() - 1]);
            write(text(pts[pts.len() - 1].y), end.x + px(9.), end.y - px(7.), false, t.fg, window, cx);
            let low = b.bottom() - px(15.);
            write(first.day.clone(), b.left() + LEFT, low, false, t.muted, window, cx);
            write(last.day.clone(), b.right() - (SIDES - LEFT), low, true, t.muted, window, cx);
            let pts = pts.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| if phase == DispatchPhase::Bubble {
                let near = b.contains(&e.position).then(|| pts.iter().enumerate().min_by_key(|(_, d)| ((at_x(b, d.x) - e.position.x).abs().as_f32() * 10.) as i64).map(|(i, _)| (n, i))).flatten();
                me.update(cx, |w, cx| if near != w.hist.hover && (near.is_some() || w.hist.hover.is_some_and(|h| h.0 == n)) { w.hist.hover = near; cx.notify() }).ok();
            });
        }).size_full();
        let line = hover.map_or(String::new(), |h| format!("{} {unit} · {}", text(points[h].y), points[h].note));
        out.child(div().id(("chart", n)).role(Role::Image).aria_label(label).w_full().h(px(148.)).child(picture)).child(small(t, line).h(px(17.)).pl(px(46.)))
    }
}
#[derive(Clone)]
struct Dot { x: f64, y: f64, day: String, note: String }

#[cfg(test)]
mod tests {
    use super::{SYSTEMTIME, day_text, long, minutes, seconds, url_text, when_day};
    #[test]
    fn times() {
        let t = |y, m, d, h| SYSTEMTIME { wYear: y, wMonth: m, wDay: d, wHour: h, wMinute: 5, ..Default::default() };
        assert_eq!(when_day(&t(2027, 1, 1, 0), &t(2027, 1, 1, 9)), "Today, 00:05");
        assert_eq!(when_day(&t(2026, 12, 31, 23), &t(2027, 1, 1, 0)), "Yesterday, 23:05");
        assert_eq!(when_day(&t(2026, 12, 30, 8), &t(2027, 1, 1, 0)), "30 Dec 2026, 08:05");
        assert_eq!(seconds("2000-03-01T00:00:10.5+00:00"), Some(951868810.));
        assert_eq!(day_text("2026-02-03"), "3 Feb");
        assert_eq!((long(252.4), long(59.6), long(3725.)), ("4m 12s".into(), "1m 00s".into(), "1h 02m".into()));
        assert_eq!((minutes(0.21), minutes(75.)), ("13s".into(), "1h 15m".into()));
        assert_eq!(url_text("čaj & 1"), "%C4%8Daj%20%26%201");
    }
}
