//! Ctrl+K: every setting, value and command in one search box, for the keyboard.
use crate::{parts::*, rows::{Kind, Row, all, find, group_of}, tabs::{Tab, settings::matches}, win::{Id, Win}};
use gpui::{prelude::*, *};
use serde_json::json;

#[derive(Default)]
pub struct Palette {
    ix: usize,
    /// The user chose a row with the arrows. Only then the space key is a switch: before that it is a letter.
    moved: bool,
    /// Show only the values of this setting.
    of: Option<&'static Row>,
    scroll: UniformListScrollHandle,
    before: Option<FocusHandle>,
}
#[derive(Clone)]
enum Hit { Set(&'static Row), Value(&'static Row, String, String), Do(usize) }

const DO: [&str; 11] = ["Open the settings page", "Save these settings as a profile", "Reset every setting to its default", "Stop reading", "Speak the text", "Open Dictionary", "Open History", "Open Voices", "Open Quick", "Open Long text", "Light or dark"];
const MOST: usize = 9;
const HIGH: f32 = 46.;
/// Lists whose values the search finds by name.
const VALUES: [Id; 4] = ["profile", "voice", "tplPick", "lang"];

/// 0: the name starts with the words, 1: one of its words does, 2: they are in it, None: they are not.
fn fit(name: &str, q: &str) -> Option<u8> {
    let n = name.to_lowercase();
    let at = n.find(q)?;
    Some(if at == 0 { 0 } else if n[..at].ends_with(|c: char| !c.is_alphanumeric()) { 1 } else { 2 })
}

impl Win {
    pub fn pal_toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pal.is_some() { return self.pal_close(window, cx) }
        if self.set.is_null() { return }
        self.menu = None;
        let before = window.focused(cx);
        let f = self.field("pal", "Search settings, values and commands…", false, window, cx);
        f.update(cx, |f, cx| f.set("", cx));
        window.focus(&f.read(cx).focus.clone(), cx);
        self.pal = Some(Palette { before, ..Default::default() });
        // The profiles and templates can be new.
        self.profiles_load(cx);
        cx.notify();
    }
    pub fn pal_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.pal.take() { window.focus(&p.before.unwrap_or_else(|| self.at_root.clone()), cx); cx.notify() }
    }
    pub fn pal_typed(&mut self, cx: &mut Context<Self>) { if let Some(p) = &mut self.pal { (p.ix, p.moved) = (0, false); p.scroll.scroll_to_item(0, ScrollStrategy::Top); cx.notify() } }

    fn pal_hits(&self, cx: &App) -> Vec<Hit> {
        let q = self.field_text("pal", cx).trim().to_lowercase();
        let values = |r: &'static Row| self.options(r.id).into_iter().filter_map(move |(v, text)| Some(Hit::Value(r, v?, text)));
        if let Some(r) = self.pal.as_ref().and_then(|p| p.of) {
            return values(r).filter(|h| matches!(h, Hit::Value(_, v, text) if q.split_whitespace().all(|w| text.to_lowercase().contains(w) || v.to_lowercase().contains(w)))).collect();
        }
        if q.is_empty() { return self.recent().into_iter().map(Hit::Set).chain((0..3).map(Hit::Do)).collect() }
        // The last number: values, then settings that change here, then commands, then settings that change only on the page.
        let mut out: Vec<(u8, u8, Hit)> = vec![];
        for h in VALUES.iter().filter_map(|id| find(id)).flat_map(values) { if let Hit::Value(_, v, text) = &h && !v.is_empty() && let Some(n) = fit(text, &q) { out.push((n, 0, h)) } }
        out.extend(all().filter(|r| matches(r, group_of(r.id), &q)).map(|r| (fit(r.name, &q).unwrap_or(2), if matches!(r.kind, Kind::Text | Kind::Key | Kind::Lines | Kind::Chain) { 3 } else { 1 }, Hit::Set(r))));
        out.extend(DO.iter().enumerate().filter_map(|(i, d)| Some((fit(d, &q)?, 2, Hit::Do(i)))));
        // The sort keeps the order of equal rows.
        out.sort_by_key(|h| (h.0, h.1));
        out.into_iter().take(MOST).map(|h| h.2).collect()
    }
    fn recent(&self) -> Vec<&'static Row> { self.local.get("recent").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| find(v.as_str()?)).take(6).collect() }
    /// Remember a setting for the empty search.
    pub fn touch(&mut self, r: &'static Row, cx: &mut Context<Self>) {
        if group_of(r.id).is_empty() { return }
        let mut l: Vec<Id> = self.recent().iter().map(|r| r.id).filter(|id| *id != r.id).collect();
        l.insert(0, r.id);
        l.truncate(6);
        if self.recent().first().is_none_or(|f| f.id != r.id) { self.keep_local("recent", json!(l), cx) }
    }

    /// Up or down by one step, or the next value.
    fn pal_step(&mut self, r: &'static Row, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.dead(r).is_some() { return }
        match r.kind {
            Kind::Check => self.flip(r, window, cx),
            Kind::Slide(..) => { let s = self.range(r.id).2; self.set_number(r.id, self.number(r.id) + if up { s } else { -s }, cx) }
            Kind::List(_) => {
                let l: Vec<String> = self.options(r.id).into_iter().filter_map(|o| o.0).filter(|v| !(r.id == "profile" && v.is_empty()) && !v.starts_with(crate::tabs::packs::PACK_ROW)).collect();
                let now = self.row_value(r.id);
                let ix = match l.iter().position(|v| *v == now) { Some(i) if up => i + 1, Some(i) => i.wrapping_sub(1), None => 0 };
                if let Some(v) = l.get(ix) { self.row_choose(r.id, v.clone(), cx) }
            }
            _ => return,
        }
        self.touch(r, cx);
        cx.notify();
    }
    fn pal_take(&mut self, h: Hit, show: bool, window: &mut Window, cx: &mut Context<Self>) {
        match h {
            Hit::Set(r) if !show && matches!(r.kind, Kind::List(_)) => {
                let now = self.row_value(r.id);
                self.field_set("pal", "", cx);
                if let Some(p) = &mut self.pal { (p.of, p.ix) = (Some(r), 0) }
                let ix = self.pal_hits(cx).iter().position(|h| matches!(h, Hit::Value(_, v, _) if *v == now)).unwrap_or(0);
                if let Some(p) = &mut self.pal { p.ix = ix; p.scroll.scroll_to_item(ix, ScrollStrategy::Center) }
                cx.notify();
            }
            Hit::Set(r) => { self.touch(r, cx); self.pal = None; self.settings_show(r, window, cx) }
            Hit::Value(r, ..) if show => { self.pal = None; self.settings_show(r, window, cx) }
            Hit::Value(r, v, _) => { self.touch(r, cx); self.pal_close(window, cx); if v != self.row_value(r.id) { self.pick(r.id, v, window, cx) } }
            Hit::Do(i) => {
                self.pal_close(window, cx);
                match i {
                    0 => self.settings_open(window, cx),
                    1 => self.profile_save(window, cx),
                    2 => self.reset_all(window, cx),
                    3 => self.stop(cx),
                    4 => { self.tab_go(Tab::Quick, window, cx); if self.offline.is_none() { self.speak_now(window, cx) } }
                    10 => self.set_dark(!self.dark, cx),
                    _ => self.tab_go([Tab::Dict, Tab::History, Tab::Voices, Tab::Quick, Tab::Long][i - 5], window, cx),
                }
            }
        }
    }
    /// The keys while the box is open. True: the key is used.
    pub fn pal_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(p) = &self.pal else { return false };
        let (ix, moved, m) = (p.ix, p.moved, &k.modifiers);
        let key = k.key.as_str();
        if m.control || m.platform || !matches!(key, "escape" | "up" | "down" | "pageup" | "pagedown" | "left" | "right" | "space" | "enter" | "tab") { return false }
        if key == "tab" { return true }
        if key == "escape" {
            // First back to the search, then close.
            if p.of.is_some() { self.pal.as_mut().unwrap().of = None; self.pal_typed(cx); self.field_set("pal", "", cx) } else { self.pal_close(window, cx) }
            return true;
        }
        let hits = self.pal_hits(cx);
        let to = match key { "up" => Some(ix.saturating_sub(1)), "down" => Some(ix + 1), "pageup" => Some(ix.saturating_sub(8)), "pagedown" => Some(ix + 8), _ => None };
        if let Some(to) = to {
            let p = self.pal.as_mut().unwrap();
            (p.ix, p.moved) = (to.min(hits.len().saturating_sub(1)), true);
            p.scroll.scroll_to_item(p.ix, ScrollStrategy::Nearest);
            cx.notify();
            return true;
        }
        let Some(h) = hits.get(ix).cloned() else { return key == "enter" };
        match (key, &h) {
            ("enter", _) => self.pal_take(h, m.alt, window, cx),
            ("left" | "right", Hit::Set(r)) if !m.shift => self.pal_step(r, key == "right", window, cx),
            ("space", Hit::Set(r)) if r.kind == Kind::Check && (moved || self.field_text("pal", cx).is_empty()) => self.pal_step(r, true, window, cx),
            _ => return false,
        }
        true
    }

    pub fn pal_box(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let p = self.pal.as_ref()?;
        let (t, now, of, scroll) = (self.theme(), p.ix, p.of, p.scroll.clone());
        let hits = self.pal_hits(cx);
        let find = self.text_box("pal", "Search settings, values and commands…", false, window, cx);
        let empty = self.field_text("pal", cx).trim().is_empty();
        let head = match of { Some(r) => format!("{} — {} values", r.name, hits.len()), None if empty && matches!(hits.first(), Some(Hit::Set(_))) => "Last used".into(), None if empty => "Commands".into(), None => String::new() };
        let help = match hits.get(now) {
            None => "Esc: close",
            Some(Hit::Do(_)) => "Enter: do it · Esc: close",
            Some(Hit::Value(..)) if of.is_some() => "Enter: use it · Esc: back",
            Some(Hit::Value(..)) => "Enter: use it · Alt+Enter: show it in Settings · Esc: close",
            Some(Hit::Set(r)) => match r.kind { Kind::Check => "← → or Space: switch · Enter: show it in Settings · Esc: close", Kind::Slide(..) => "← →: change · Enter: show it in Settings · Esc: close", Kind::List(_) => "← →: change · Enter: all values · Alt+Enter: show it in Settings", _ => "Enter: show it in Settings · Esc: close" },
        };
        let (n, high) = (hits.len(), (hits.len() as f32 * HIGH).min(MOST as f32 * HIGH));
        let rows = uniform_list("pal-rows", n, cx.processor(move |w, r: std::ops::Range<usize>, _, cx| r.map(|i| w.pal_row(i, hits[i].clone(), i == now, t, cx)).collect::<Vec<_>>())).track_scroll(&scroll).size_full();
        let bar = self.scroll_bar("pal-list", Roll::Page(scroll.0.borrow().base_handle.clone()), cx);
        Some(deferred(div().id("pal-shade").occlude().absolute().size_full().top_0().left_0().bg(rgba(0x00000066)).flex().justify_center().pt(px(70.)).on_click(cx.listener(|w, _, window, cx| w.pal_close(window, cx)))
            .child(card(t).id("pal-card").role(Role::Dialog).aria_label("Search settings, values and commands").occlude().w(px(640.)).h_auto().self_start().p(px(12.)).shadow_lg().flex().flex_col().gap(px(8.)).on_click(|_, _, cx| cx.stop_propagation())
                .child(find).when(!head.is_empty(), |d| d.child(small(t, head)))
                .child(if n == 0 { div().py(px(10.)).text_color(t.muted).child("Nothing has these words.") } else { div().relative().h(px(high)).child(rows).child(bar) })
                .child(small(t, help)))).with_priority(15))
    }
    fn pal_row(&self, i: usize, h: Hit, now: bool, t: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let take = h.clone();
        let tag = |s: &str| div().flex_none().px(px(6.)).rounded(px(5.)).bg(t.code).text_size(px(11.)).line_height(px(18.)).text_color(t.muted).child(s.to_string());
        let line = div().id(("pal", i)).role(Role::ListBoxOption).aria_selected(now).w_full().h(px(HIGH)).px(px(10.)).flex().items_center().gap(px(10.)).rounded(px(8.)).cursor_pointer().when(now, |d| d.bg(t.seg_on)).hover(move |d| d.bg(if now { t.seg_on } else { t.hover }))
            .on_click(cx.listener(move |w, _, window, cx| { cx.stop_propagation(); w.pal_take(take.clone(), false, window, cx) }));
        match h {
            Hit::Do(d) => line.aria_label(DO[d]).child(div().text_color(t.muted).child("▸")).child(DO[d]),
            Hit::Value(r, v, text) => {
                let used = v == self.row_value(r.id);
                let label = match v.split_once(':') { Some((engine, _)) if r.id == "voice" || r.id == "lvoice" => engine.to_string(), _ => r.name.to_string() };
                line.aria_label(format!("{}: {text}", r.name)).child(tag(&label)).child(div().flex_1().min_w_0().truncate().child(text)).child(div().flex_none().text_size(px(12.)).text_color(if used { t.ok } else { t.muted }).child(if used { "in use" } else { "" }))
            }
            Hit::Set(r) => {
                let (dead, value) = (self.dead(r), self.shown(r));
                let can = dead.is_none();
                let more = |id: &'static str, s: &str, up: bool| button(t, (id, i), s.to_string(), Look::Small, can).aria_label(format!("{}: {}", r.name, if up { "more" } else { "less" })).when(can, |b| b.on_click(cx.listener(move |w, _, window, cx| { cx.stop_propagation(); w.pal_step(r, up, window, cx) })));
                let left = div().flex_1().min_w_0().flex().flex_col().line_height(px(18.)).child(div().truncate().child(r.name)).child(div().truncate().text_size(px(12.)).text_color(if can { t.muted } else { t.warn_fg }).child(dead.unwrap_or_else(|| group_of(r.id).to_string())));
                let right = match r.kind {
                    Kind::Check => div().child(check(t, ("pal-on", i), "", self.get(r) == true, can).aria_label(r.name).when(can, |b| b.on_click(cx.listener(move |w, _, window, cx| { cx.stop_propagation(); w.pal_step(r, true, window, cx) })))),
                    Kind::Slide(..) | Kind::List(_) => div().flex().items_center().gap(px(6.)).child(more("pal-less", "‹", false)).child(div().min_w(px(70.)).max_w(px(230.)).truncate().text_align(TextAlign::Center).child(value.clone())).child(more("pal-more", "›", true)),
                    _ => div().max_w(px(260.)).truncate().text_color(t.muted).child(value.clone()),
                };
                line.aria_label(format!("{}: {value}", r.name)).child(left).child(right.flex_none())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_that_starts_with_the_words_is_first() {
        use super::fit;
        assert_eq!((fit("Voice", "voi"), fit("Open Voices", "voi"), fit("Invoice", "voi"), fit("Speed", "voi")), (Some(0), Some(1), Some(2), None));
        assert_eq!(fit("Čeština", "češ"), Some(0));
    }
}
