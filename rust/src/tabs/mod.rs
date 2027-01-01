//! The tabs of the window and their order for Ctrl+Tab.
pub mod dict;
pub mod history;
pub mod long;
pub mod packs;
pub mod settings;
pub mod voices;

use crate::{parts::{Look, button}, win::Win};
use gpui::{prelude::*, *};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab { Quick, Long, Dict, Voices, History, Settings }
pub const TABS: [(Tab, &str); 6] = [(Tab::Quick, "Quick"), (Tab::Long, "Long text"), (Tab::Dict, "Dictionary"), (Tab::Voices, "Voices"), (Tab::History, "History"), (Tab::Settings, "Settings")];

pub struct Tabs {
    pub now: Tab,
    /// Last used first.
    recent: Vec<Tab>,
    /// Ctrl is still down after Ctrl+Tab: how far the walk through `recent` is.
    walk: usize,
    end: Option<Task<()>>,
}
impl Default for Tabs { fn default() -> Self { Self { now: Tab::Quick, recent: TABS.iter().map(|t| t.0).collect(), walk: 0, end: None } } }
impl Tabs {
    fn next(&mut self) -> Tab { self.walk = (self.walk + 1) % self.recent.len(); self.recent[self.walk] }
    /// Ctrl went up, or the user clicked a tab: only now the order changes.
    fn land(&mut self) { self.walk = 0; let now = self.now; self.recent.retain(|t| *t != now); self.recent.insert(0, now) }
}

impl Win {
    pub fn tab_go(&mut self, to: Tab, window: &mut Window, cx: &mut Context<Self>) { self.tab_show(to, window, cx); self.tabs.land() }
    pub fn tab_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.tabs.next();
        self.tab_show(to, window, cx);
        // If the window does not hear that Ctrl went up, look at it now and then.
        self.tabs.end = Some(cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            if this.update_in(cx, |w, window, _| { let up = !window.modifiers().control; if up { w.tabs.land() } up }).unwrap_or(true) { break }
        }));
    }
    pub fn tab_land(&mut self) { if self.tabs.walk > 0 { self.tabs.end = None; self.tabs.land() } }
    fn tab_show(&mut self, to: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.now == to { return }
        self.tabs.now = to;
        self.menu = None;
        match to { Tab::History => self.hist_load(cx), Tab::Dict => self.dict_load(cx), Tab::Long => self.long_open(cx), Tab::Settings => self.sets_load(cx), Tab::Voices => self.voices_load(cx), _ => {} }
        window.focus(&if to == Tab::Quick { self.ed.read(cx).focus_handle(cx) } else { self.at_root.clone() }, cx);
        cx.notify();
    }
    pub fn tab_bar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.theme();
        div().id("tabs").role(Role::TabList).flex().gap(px(4.)).children(TABS.into_iter().map(|(tab, name)| {
            let on = self.tabs.now == tab;
            button(t, name, name, if on { Look::On } else { Look::Small }, true).role(Role::Tab).aria_selected(on).on_click(cx.listener(move |w, _, window, cx| w.tab_go(tab, window, cx)))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Tab, Tabs};
    #[test]
    fn ctrl_tab_order() {
        let mut t = Tabs::default();
        let click = |t: &mut Tabs, to| { t.now = to; t.land() };
        click(&mut t, Tab::Voices);
        // One press and release: back and forth.
        for want in [Tab::Quick, Tab::Voices, Tab::Quick] { t.now = t.next(); assert_eq!(t.now, want); t.land() }
        // Three presses with Ctrl down: a walk. The tab at the start stays the partner.
        for _ in 0..3 { t.now = t.next() }
        assert_eq!(t.now, Tab::Dict);
        t.land();
        assert_eq!(t.next(), Tab::Quick);
        // The walk goes round.
        t.walk = 0;
        for _ in 0..6 { t.now = t.next() }
        assert_eq!(t.now, Tab::Dict);
    }
}
