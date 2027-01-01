//! The reading card: a small window over all other windows that shows the words of a hotkey read. It never takes the focus.
use crate::{frame, md, win::Win, words::{self, Block, Seg}};
use gpui::{prelude::*, *};
use serde_json::json;
use std::{collections::HashMap, rc::Rc, sync::atomic::{AtomicIsize, Ordering::SeqCst}, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::{HWND, LPARAM, LRESULT, WPARAM}, UI::WindowsAndMessaging::*};

pub const TITLE: &str = "Supertonic reading card";
const SAMPLE: [&str; 4] = ["This is the reading card.", "It appears over whatever window you pressed the hotkey in, and it takes itself away when the read ends.", "The sentence being read is tinted and the spoken word is red.", "Change the size until this looks right, then close the card."];
const FADE_IN: f32 = 0.18;
const FADE_OUT: f32 = 0.15;
/// The place below the card.
const BELOW: f64 = 110.;

/// Height of one line of text, and of the card.
pub fn line(pt: f64) -> f64 { (pt * 4. / 3. * 1.33).round() }
pub fn height(rows: f64, line: f64, head: f64) -> f64 { 16. + head + 7. + rows * (line + 7.) + 11. + 3. + 13. }

/// Rows, letter size in points, width.
type Shape = (f64, f64, f64);
pub struct Card {
    win: Entity<Win>,
    shape: Shape,
    /// The text of the card on trial. A real card shows the read of the window.
    trial: bool,
    blocks: (u64, Rc<Vec<Block>>),
    /// How far the text is scrolled, and where it should be.
    at: f32,
    goal: f32,
    drawn: Instant,
    born: Instant,
    ends: Option<Instant>,
    pub draws: u64,
}

struct Scene { blocks: Rc<Vec<Block>>, idx: usize, word: Vec<usize>, head: String, part: f32 }

impl Card {
    fn scene(&mut self, cx: &App) -> Option<Scene> {
        let w = self.win.read(cx);
        let num = |v: f64| format!("{}x", (v * 100.).round() / 100.);
        if self.trial {
            if self.blocks.1.is_empty() { let s = SAMPLE.map(String::from); self.blocks.1 = Rc::new(words::flow(&s, &[1.; 4], &HashMap::new())) }
            return Some(Scene { blocks: self.blocks.1.clone(), idx: 1, word: vec![1], head: format!("Reading  ·  {}", num(w.speed)), part: 0.3 });
        }
        let r = w.read.as_ref()?;
        let rich = w.flag("overlay_rich");
        if self.blocks.0 != r.run {
            self.blocks = (r.run, if rich { r.blocks.clone() } else { Rc::new(plain(r.list.iter().map(|s| s.show.as_str()))) });
            (self.at, self.goal) = (0., 0.);
        }
        let (n, st) = (r.list.len().max(1), w.audio.status());
        let inside = if st.length > 0. && r.playing { (st.heard / st.length).min(1.) } else { 0. };
        Some(Scene { blocks: self.blocks.1.clone(), idx: r.idx, word: r.marked.clone(), head: format!("{}  ·  {}", if r.held() { "Paused" } else { "Reading" }, num(r.list.get(r.idx).map_or(w.speed, |s| s.speed.max(0.01)).max(if r.waiting { w.speed } else { 0. }))), part: ((r.idx as f64 + inside) / n as f64).min(1.) as f32 })
    }
}

/// All sentences in one paragraph, with their marks as they are.
fn plain<'a>(shows: impl Iterator<Item = &'a str>) -> Vec<Block> {
    let mut b = Block { kind: md::Kind::Para, text: String::new(), segs: vec![], looks: vec![] };
    for (i, s) in shows.enumerate() {
        if i > 0 { b.text.push(' ') }
        let from = b.text.len();
        b.text.push_str(&s.replace('\n', " "));
        b.segs.push(Seg { i, range: from..b.text.len(), words: words::split(s).into_iter().map(|w| Some(from + w.start..from + w.end)).collect() });
    }
    vec![b]
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draws += 1;
        let now = Instant::now();
        let step = now.duration_since(self.drawn).as_secs_f32().min(0.1);
        self.drawn = now;
        let left = self.goal - self.at;
        if left.abs() < 0.5 { self.at = self.goal } else { self.at += left * (1. - (-step / 0.07).exp()) }
        let show = match self.ends { Some(t) => 1. - now.duration_since(t).as_secs_f32() / FADE_OUT, None => now.duration_since(self.born).as_secs_f32() / FADE_IN }.clamp(0., 1.);
        if self.at != self.goal || (show < 1. && self.ends.is_none()) || (show > 0. && self.ends.is_some()) { window.request_animation_frame() }
        let (rows, pt, _) = self.shape;
        let p = |v: f64| px(v as f32);
        let row = line(pt) + 7.;
        let Some(s) = self.scene(cx) else { return div() };
        let mut spot = None;
        let mut list = vec![];
        for b in s.blocks.iter() {
            let mut marks: Vec<(std::ops::Range<usize>, HighlightStyle)> = vec![];
            let mut looks: Vec<_> = b.looks.iter().map(|(at, l)| (at.clone(), HighlightStyle { font_weight: l.bold.then_some(FontWeight::BOLD), font_style: l.italic.then_some(FontStyle::Italic), ..Default::default() })).collect();
            looks.sort_by_key(|l| l.0.start);
            for g in &b.segs {
                let on = g.i == s.idx;
                let tint = |red: bool, done: bool| HighlightStyle { color: Some(if red { rgb(0xff4d4d) } else if done { rgb(0x666c76) } else { rgb(0xcdd3dc) }.into()), background_color: on.then_some(if red { rgb(0x3b2226) } else { rgb(0x24272c) }.into()), ..Default::default() };
                let mut at = g.range.start;
                let mut hits: Vec<_> = if on { s.word.iter().filter_map(|k| g.words.get(*k).cloned().flatten()).collect() } else { vec![] };
                hits.sort_by_key(|h| h.start);
                if on { spot = Some((list.len(), hits.first().map_or(at, |h| h.start))) }
                for h in hits {
                    if h.start > at { marks.push((at..h.start, tint(false, true))) }
                    if h.end > h.start.max(at) { marks.push((h.start.max(at)..h.end, tint(true, false))) }
                    at = at.max(h.end);
                }
                if g.range.end > at { marks.push((at..g.range.end, tint(false, g.i < s.idx))) }
            }
            let text = StyledText::new(b.text.clone()).with_highlights(combine_highlights(looks, marks));
            let layout = text.layout().clone();
            let body = div().w_full().child(text);
            let body = match b.kind { md::Kind::Heading(_) => body.font_weight(FontWeight::BOLD), md::Kind::Item => body.pl(px(6.)), md::Kind::Quote => body.pl(px(12.)).text_color(rgb(0x767c86)), md::Kind::Para => body };
            list.push((body, layout));
        }
        let target = spot.map(|(i, at)| (list[i].1.clone(), at));
        let (me, seen) = (cx.entity().downgrade(), rows * row);
        // After the text has its places: the row of the live word goes to the middle.
        let look = canvas(move |all, _, cx| {
            let Some(y) = target.and_then(|(l, at)| l.position_for_index(at)).map(|p| f32::from(p.y - all.top())) else { return };
            let row = row as f32;
            let last = (f32::from(all.size.height) - seen as f32).max(0.);
            let goal = (((y / row).round() - ((rows as f32 - 1.) / 2.).floor()) * row).clamp(0., last);
            me.update(cx, |c, cx| if (c.goal - goal).abs() > 0.5 { if c.draws < 3 { c.at = goal } c.goal = goal; cx.notify(); }).ok();
        }, |_, _, _, _| {}).absolute().inset_0();
        let win = self.win.clone();
        div().size_full().rounded(px(18.)).bg(rgb(0x1b1d21)).border_1().border_color(rgb(0x2b2e34)).opacity(show).overflow_hidden().pt(px(15.)).px(px(21.)).flex().flex_col().font_family("Segoe UI").text_color(rgb(0xcdd3dc))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| win.update(cx, |w, cx| w.card_close(cx)))
            .child(div().flex_none().h(p(line(8.))).mb(px(7.)).text_size(p(8. * 4. / 3.)).line_height(p(line(8.))).font_weight(FontWeight::BOLD).text_color(rgb(0x767c86)).child(s.head))
            .child(div().flex_none().h(p(seen)).relative().overflow_hidden().text_size(p(pt * 4. / 3.)).line_height(p(row))
                .child(div().absolute().left_0().right_0().top(px(-self.at.round())).children(list.into_iter().map(|l| l.0)).child(look)))
            .child(div().flex_none().mt(px(11.)).h(px(3.)).rounded(px(2.)).bg(rgb(0x2b2e34)).child(div().h_full().rounded(px(2.)).w(relative(s.part)).bg(rgb(0xff4d4d))))
    }
}

/// GPUI answers "activate" to each click, also for a window that must not have the focus. So this answer comes first.
unsafe fn keep_focus(card: HWND) {
    static GPUI: AtomicIsize = AtomicIsize::new(0); // the same for all windows of GPUI
    unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == WM_MOUSEACTIVATE { return MA_NOACTIVATE as isize }
        unsafe { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(GPUI.load(SeqCst)), h, msg, w, l) }
    }
    if card.is_null() { return }
    let now = unsafe { GetWindowLongPtrW(card, GWLP_WNDPROC) };
    if now == proc as *const () as isize { return }
    unsafe { GPUI.store(now, SeqCst); SetWindowLongPtrW(card, GWLP_WNDPROC, proc as *const () as isize) };
}

impl Win {
    /// A hotkey read begins. The card stays away when a page in the browser shows the words itself.
    pub fn card_begin(&mut self, cx: &mut Context<Self>) {
        let Some((run, session)) = self.read.as_ref().and_then(|r| Some((r.run, r.key.clone()?))) else { return self.card_close(cx) };
        if !self.flag("overlay_enabled") { return self.card_close(cx) }
        if !self.set["overlay_skip_when_page_highlights"].as_bool().unwrap_or(false) { return self.card_open(false, cx) }
        self.call(cx, |api| api.get("/api/now-playing/state").unwrap_or_default(), move |w, s, cx| {
            if !w.card_run(run) { return }
            if s["listeners"].as_u64().unwrap_or(0) == 0 { return w.card_open(false, cx) }
            w.card_close(cx);
            // A page listens. When it does not find the text in 2.5 s, the card opens after all.
            w.call(cx, move |api| {
                let end = Instant::now() + Duration::from_millis(2500);
                while Instant::now() < end {
                    let s = api.get("/api/now-playing/state").unwrap_or_default();
                    if s["session"] == json!(session) && s["matched"].as_u64().unwrap_or(0) > 0 { return true }
                    std::thread::sleep(Duration::from_millis(100));
                }
                false
            }, move |w, found, cx| if !found && w.card_run(run) { w.card_open(false, cx) });
        });
    }
    /// This read still goes on, also when it is paused.
    fn card_run(&self, run: u64) -> bool { self.read.as_ref().is_some_and(|r| r.run == run && (r.playing || r.held())) }

    pub fn card_open(&mut self, trial: bool, cx: &mut Context<Self>) {
        let shape: Shape = (self.number("overlayRows").clamp(1., 20.), self.number("overlayFontSize").clamp(9., 28.), self.number("overlayWidth").clamp(400., 1600.));
        if let Some(h) = self.card.take() {
            h.update(cx, |_, window, _| window.remove_window()).ok();
        }
        let (rows, pt, wide) = shape;
        let high = height(rows, line(pt), line(8.));
        let me = cx.entity();
        self.cards += 1;
        let number = self.cards;
        cx.spawn(async move |this, cx| {
            let options = cx.update(|cx| {
                let screen = cx.primary_display().map_or(Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.))), |d| d.bounds());
                let (w, h) = (px(wide as f32).min(screen.size.width), px(high as f32).min(screen.size.height));
                let at = point(screen.left() + (screen.size.width - w) / 2., (screen.bottom() - px(BELOW as f32) - h).max(screen.top()));
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(at, size(w, h)))), titlebar: None, focus: false, kind: WindowKind::PopUp, is_movable: false, is_resizable: false, is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Transparent, inactive_frame_interval: None, ..Default::default()
                }
            });
            let win = me.clone();
            let opened = cx.update(|cx| cx.open_window(options, move |window, cx| {
                window.set_window_title(TITLE);
                cx.new(|cx| {
                    cx.observe(&win, |c: &mut Card, _, cx| if !c.trial { cx.notify() }).detach();
                    Card { win, shape, trial, blocks: (0, Rc::new(vec![])), at: 0., goal: 0., drawn: Instant::now(), born: Instant::now(), ends: None, draws: 0 }
                })
            })).await;
            let Ok(h) = opened else { return };
            // A click must not take the focus from the program in front.
            unsafe { let w = frame::window_of(TITLE) as _; SetWindowLongPtrW(w, GWL_EXSTYLE, GetWindowLongPtrW(w, GWL_EXSTYLE) | WS_EX_NOACTIVATE as isize); keep_focus(w) };
            // The read can end while the window opens.
            let keep = this.update(cx, |w, _| { let keep = w.cards == number && (trial || w.read.as_ref().is_some_and(|r| r.key.is_some() && (r.playing || r.held()))); if keep { w.card = Some(h) } keep }).unwrap_or(false);
            if !keep { h.update(cx, |_, window, _| window.remove_window()).ok(); return }
            if trial { cx.background_executor().timer(Duration::from_secs(6)).await; this.update(cx, |w, cx| if w.cards == number { w.card_close(cx) }).ok(); }
        }).detach();
    }

    pub fn card_close(&mut self, cx: &mut Context<Self>) {
        self.cards += 1;
        let Some(h) = self.card.take() else { return };
        cx.spawn(async move |_, cx| {
            h.update(cx, |c, _, cx| { c.ends = Some(Instant::now()); cx.notify() }).ok();
            cx.background_executor().timer(Duration::from_secs_f32(FADE_OUT + 0.03)).await;
            h.update(cx, |_, window, _| window.remove_window()).ok();
        }).detach();
    }
}
