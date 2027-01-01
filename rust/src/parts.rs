//! Parts that all tabs use: colours, buttons, lists, sliders, text boxes, questions. Colours are the ones of static/index.html.
use crate::{input::{Input, Typed}, win::{Id, Win}};
use gpui::{prelude::*, *};
use serde_json::{Map, Value, json};
use std::{cell::Cell, rc::Rc, time::{Duration, Instant}};

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Rgba, pub card: Rgba, pub fg: Rgba, pub muted: Rgba, pub line: Rgba, pub accent: Rgba, pub accent_fg: Rgba, pub field: Rgba,
    pub seg_on: Rgba, pub hover: Rgba, pub warn_fg: Rgba, pub warn_bg: Rgba, pub warn_line: Rgba, pub error: Rgba, pub ok: Rgba, pub code: Rgba,
}
pub fn theme(dark: bool) -> Theme {
    let c = |l: u32, d: u32| rgb(if dark { d } else { l });
    Theme {
        bg: c(0xf6f7f9, 0x101216), card: c(0xffffff, 0x181b21), fg: c(0x16181d, 0xe8eaee), muted: c(0x6b7280, 0x9aa1ad), line: c(0xe3e6ea, 0x2a2f39),
        accent: c(0x3b5bfd, 0x6b83ff), accent_fg: c(0xffffff, 0x0b0d11), field: c(0xfbfbfd, 0x12151a), seg_on: c(0xccd7ff, 0x33406f), hover: c(0xe7ebf7, 0x232a3a),
        warn_fg: c(0x92400e, 0xf3bf5c), warn_bg: c(0xfdf3e3, 0x2a2210), warn_line: c(0xedc689, 0x574620), error: c(0xd13b3b, 0xff7b7b), ok: c(0x15803d, 0x33a865), code: c(0xeceff4, 0x22262e),
    }
}

struct Tip(SharedString, Theme);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px_2().py_1().max_w(px(360.)).rounded(px(6.)).border_1().border_color(self.1.line).bg(self.1.card).text_color(self.1.fg).text_size(px(12.)).font_family("Segoe UI").child(self.0.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look { Plain, Main, Small, On }

pub fn button(t: Theme, id: impl Into<ElementId>, text: impl Into<SharedString>, look: Look, on: bool) -> Stateful<Div> {
    let text = text.into();
    let b = div().id(id).role(Role::Button).aria_label(text.clone()).flex().flex_none().items_center().justify_center().rounded(px(8.)).border_1().whitespace_nowrap().child(text);
    let b = match look {
        Look::Main => b.px(px(18.)).h(px(36.)).font_weight(FontWeight::SEMIBOLD).bg(t.accent).border_color(t.accent).text_color(t.accent_fg),
        Look::Plain => b.px(px(14.)).h(px(36.)).bg(t.card).border_color(t.line),
        Look::Small => b.px(px(9.)).h(px(28.)).text_size(px(13.)).bg(t.card).border_color(t.line),
        Look::On => b.px(px(9.)).h(px(28.)).text_size(px(13.)).bg(t.seg_on).border_color(t.accent),
    };
    let b = b.focus_visible(move |s| s.border_color(t.accent).shadow(vec![ring(t)]));
    if on { b.tab_index(10).cursor_pointer().hover(move |s| if look == Look::Main { s.opacity(0.9) } else { s.bg(t.hover) }) } else { b.opacity(0.5) }
}
pub fn ring(t: Theme) -> BoxShadow { BoxShadow { color: Hsla::from(t.accent).opacity(0.35), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.), inset: false } }
pub fn tip(b: Stateful<Div>, t: Theme, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    b.tooltip(move |_, cx| cx.new(|_| Tip(text.clone(), t)).into())
}

pub fn card(t: Theme) -> Div { div().p(px(12.)).rounded(px(12.)).border_1().border_color(t.line).bg(t.card) }
pub fn small(t: Theme, s: impl Into<SharedString>) -> Div { div().text_size(px(12.)).line_height(px(17.)).text_color(t.muted).child(s.into()) }
pub fn progress(t: Theme, part: f64) -> Div {
    div().h(px(6.)).w_full().rounded_full().bg(t.line).overflow_hidden().child(div().h_full().w(relative(part.clamp(0., 1.) as f32)).rounded_full().bg(t.accent))
}
/// A check box with its text.
pub fn check(t: Theme, id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool, live: bool) -> Stateful<Div> {
    let text = text.into();
    let mark = div().flex_none().size(px(18.)).flex().items_center().justify_center().rounded(px(5.)).border_1().text_size(px(12.)).font_weight(FontWeight::BOLD)
        .border_color(if on { t.accent } else { t.muted }).bg(if on { t.accent } else { t.field }).text_color(t.accent_fg).when(on, |d| d.child("✓"));
    let b = div().id(id).role(Role::CheckBox).aria_label(text.clone()).aria_toggled(if on { Toggled::True } else { Toggled::False }).flex().items_center().gap(px(8.)).px(px(3.)).py(px(2.)).rounded(px(6.)).border_1().border_color(transparent_black()).child(mark)
        .when(!text.is_empty(), |d| d.child(div().min_w_0().child(text)));
    if live { b.tab_index(10).cursor_pointer().focus_visible(move |s| s.border_color(t.accent)) } else { b.opacity(0.5) }
}
/// "12.4 MB"
pub fn megabytes(n: f64) -> String { if n >= 1e9 { format!("{:.2} GB", n / 1e9) } else if n >= 1e6 { format!("{:.0} MB", n / 1e6) } else { format!("{:.0} KB", n / 1e3) } }

/// The place where a list or a page scrolls.
#[derive(Clone)]
pub enum Roll { Page(ScrollHandle), List(ListState) }
impl Roll {
    fn now(&self) -> (Pixels, Pixels, Pixels) {
        match self {
            Roll::Page(h) => (-h.offset().y, h.max_offset().y, h.bounds().size.height),
            Roll::List(l) => (-l.scroll_px_offset_for_scrollbar().y, l.max_offset_for_scrollbar().y, l.viewport_bounds().size.height),
        }
    }
    fn to(&self, y: Pixels) { match self { Roll::Page(h) => h.set_offset(point(h.offset().x, -y)), Roll::List(l) => l.set_offset_from_scrollbar(point(px(0.), -y)) } }
}

/// One row of an open list: `(value, text)`. A row without a value is a group title.
pub type Opt = (Option<String>, String);
pub struct Menu { pub which: Id, pub ix: usize, all: Rc<Vec<Opt>>, pub rows: Rc<Vec<usize>>, pub typed: String, typed_at: Instant, scroll: UniformListScrollHandle }
/// A list longer than this gets a search.
const FIND_AT: usize = 9;
const ROW: f32 = 30.;

impl Menu {
    fn finds(&self) -> bool { self.all.len() > FIND_AT }
    fn narrow(&mut self) {
        let words: Vec<String> = self.typed.split_whitespace().map(str::to_lowercase).collect();
        let (mut rows, mut title) = (vec![], None);
        for (i, (v, text)) in self.all.iter().enumerate() {
            if v.is_none() { title = Some(i); continue }
            // A voice can also be found by its short name: "M3" or "kathleen".
            let low = format!("{text} {}", v.as_ref().unwrap()).to_lowercase();
            if words.iter().all(|w| low.contains(w)) { rows.extend(title.take()); rows.push(i) }
        }
        self.ix = rows.iter().position(|i| self.all[*i].0.is_some()).unwrap_or(0);
        self.rows = Rc::new(rows);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }
}

pub struct Area { pub ed: Entity<gpdoc::EditorView>, revision: u64, text: String }

type Act = Box<dyn FnOnce(&mut Win, String, &mut Window, &mut Context<Win>)>;
/// A question in front of the window.
pub struct Ask { title: String, text: String, yes: String, field: bool, act: Act, before: Option<FocusHandle> }

impl Win {
    pub fn handle(&self, id: Id, cx: &App) -> FocusHandle { self.handles.borrow_mut().entry(id).or_insert_with(|| cx.focus_handle().tab_index(10).tab_stop(true)).clone() }
    pub fn scroll(&self, id: Id) -> ScrollHandle { self.scrolls.borrow_mut().entry(id).or_default().clone() }

    // ---- list -----------------------------------------------------------------------------

    /// A field that opens a list. `name` is the label for a screen reader, and above the field when `label` is true.
    #[allow(clippy::too_many_arguments)]
    pub fn select(&self, which: Id, name: impl Into<SharedString>, label: bool, width: Option<f32>, on: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let (t, name) = (self.theme(), name.into());
        let text = self.value_text(which);
        let handle = self.handle(which, cx);
        let open = self.menu.as_ref().filter(|m| m.which == which);
        let focused = handle.is_focused(window);
        let mut field = div().id(which).role(Role::ComboBox).aria_label(format!("{name}: {text}")).aria_expanded(open.is_some()).relative().w_full().flex().items_center().h(px(36.)).px(px(10.)).rounded(px(8.)).border_1()
            .border_color(if focused { t.accent } else { t.line }).bg(t.field)
            .child(div().flex_1().min_w_0().truncate().child(text)).child(div().flex_none().pl(px(6.)).text_size(px(10.)).text_color(t.muted).child("▼"));
        if on {
            field = field.track_focus(&handle).cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(move |w, _, window, cx| { cx.stop_propagation(); w.menu_open(which, window, cx) }))
                .on_key_down(cx.listener(move |w, e, window, cx| w.menu_key(which, e, window, cx)));
        } else { field = field.opacity(0.5) }
        if let Some(m) = open {
            let (all, shown, now) = (m.all.clone(), m.rows.clone(), m.ix);
            let rows = uniform_list("rows", shown.len(), cx.processor(move |_, r: std::ops::Range<usize>, _, cx| r.map(|i| {
                let (value, text) = all[shown[i]].clone();
                match value {
                    None => div().id(i).h(px(ROW)).px(px(12.)).pt(px(8.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.muted).truncate().child(text),
                    Some(v) => div().id(i).role(Role::ListBoxOption).aria_label(text.clone()).aria_selected(i == now).h(px(ROW)).px(px(12.)).py(px(5.)).cursor_pointer().truncate().when(i == now, |d| d.bg(t.seg_on)).hover(move |s| s.bg(t.hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |w, _, window, cx| { cx.stop_propagation(); w.menu = None; w.pick(which, v.clone(), window, cx); cx.notify() })).child(text),
                }
            }).collect::<Vec<_>>())).track_scroll(&m.scroll).size_full();
            let high = (m.rows.len().max(1) as f32 * ROW).min(380.);
            let bar = self.scroll_bar("menu", Roll::Page(m.scroll.0.borrow().base_handle.clone()), cx);
            let find = m.finds().then(|| div().px(px(12.)).py(px(6.)).border_b_1().border_color(t.line).text_size(px(12.)).text_color(if m.typed.is_empty() { t.muted } else { t.fg })
                .child(if m.typed.is_empty() { "Type to search the list".to_string() } else { format!("Search: {}", m.typed) }));
            let body = div().occlude().min_w(px(width.unwrap_or(330.))).max_w(px(560.)).rounded(px(8.)).border_1().border_color(t.line).bg(t.card).shadow_lg().children(find)
                .child(div().relative().py(px(4.)).child(div().id("listbox").h(px(high)).w(px(width.unwrap_or(0.).max(if m.finds() { 400. } else { 0. }))).min_w_full().role(Role::ListBox).child(rows)).child(bar))
                .when(m.rows.is_empty(), |d| d.child(div().px(px(12.)).pb(px(8.)).text_color(t.muted).child("Nothing found")))
                .on_mouse_down_out(cx.listener(|w, _, _, cx| { w.menu = None; cx.notify() }));
            field = field.child(div().absolute().left_0().top(px(38.)).child(deferred(anchored().snap_to_window_with_margin(px(8.)).child(body)).with_priority(5)));
        }
        let cell = div().flex().flex_col().gap(px(4.)).when(label, |d| d.child(div().text_size(px(12.)).text_color(t.muted).child(name))).child(field);
        match width { Some(x) => cell.flex_none().w(px(x)), None => cell.flex_1().min_w(px(170.)) }
    }
    pub fn value_text(&self, which: Id) -> String {
        if let Some(t) = self.quick_text(which) { return t }
        let v = self.value(which);
        self.options(which).into_iter().find(|o| o.0.as_deref() == Some(&v)).map_or(v, |o| o.1)
    }

    pub fn menu_open(&mut self, which: Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.as_ref().is_some_and(|m| m.which == which) { self.menu = None; return cx.notify() }
        let (opts, now) = (self.options(which), self.value(which));
        if opts.is_empty() { return }      // the server has not sent the values yet
        let ix = opts.iter().position(|o| o.0.as_ref() == Some(&now)).or_else(|| opts.iter().position(|o| o.0.is_some())).unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(ix, ScrollStrategy::Center);
        self.menu = Some(Menu { which, ix, rows: Rc::new((0..opts.len()).collect()), all: Rc::new(opts), typed: String::new(), typed_at: Instant::now(), scroll });
        window.focus(&self.handle(which, cx), cx);
        cx.notify();
    }
    /// Keys of a list: arrows, Home, End, Enter, Esc. Letters search a long list, or jump in a short one.
    pub fn menu_key(&mut self, which: Id, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if k.modifiers.control || k.modifiers.alt { return }
        let key = k.key.as_str();
        let letter = k.key_char.as_ref().filter(|c| !c.is_empty() && !matches!(key, "enter" | "tab" | "escape" | "backspace"));
        if self.menu.is_none() {
            match key {
                "enter" | "space" | "down" | "up" => self.menu_open(which, window, cx),
                _ if letter.is_some() => self.menu_open(which, window, cx),
                _ => return,
            }
            if matches!(key, "enter" | "space" | "down" | "up") { return cx.stop_propagation() }
        }
        let Some(m) = self.menu.as_mut() else { return };
        let title = |i: usize| m.all[m.rows[i]].0.is_none();
        let step = |from: usize, by: isize| { let mut i = from as isize; loop { i += by; if i < 0 || i as usize >= m.rows.len() { return from } if !title(i as usize) { return i as usize } } };
        let last = m.rows.len();
        let go = match key {
            "enter" => { let v = m.rows.get(m.ix).and_then(|i| m.all[*i].0.clone()); self.menu = None; if let Some(v) = v { self.pick(which, v, window, cx) } None }
            "space" if !m.finds() || m.typed.is_empty() => { let v = m.rows.get(m.ix).and_then(|i| m.all[*i].0.clone()); self.menu = None; if let Some(v) = v { self.pick(which, v, window, cx) } None }
            "escape" if m.finds() && !m.typed.is_empty() => { m.typed.clear(); m.narrow(); None }
            "escape" => { self.menu = None; None }
            "tab" => { self.menu = None; return }
            "down" => Some(step(m.ix, 1)), "up" => Some(step(m.ix, -1)),
            "pagedown" => Some((0..10).fold(m.ix, |i, _| step(i, 1))), "pageup" => Some((0..10).fold(m.ix, |i, _| step(i, -1))),
            "home" => Some(step(0, 1)).filter(|_| last > 0 && title(0)).or(Some(0)), "end" if last > 0 => Some(if title(last - 1) { step(last - 1, -1) } else { last - 1 }),
            "backspace" if m.finds() => { m.typed.pop(); m.narrow(); None }
            _ => {
                let Some(c) = letter else { return };
                if m.finds() { m.typed.push_str(c); m.narrow(); None } else {
                    if m.typed_at.elapsed() > Duration::from_millis(900) { m.typed.clear() }
                    m.typed.push_str(&c.to_lowercase());
                    m.typed_at = Instant::now();
                    m.all.iter().position(|(v, t)| v.is_some() && t.to_lowercase().starts_with(&m.typed))
                }
            }
        };
        if let (Some(ix), Some(m)) = (go, self.menu.as_mut()) && ix < m.rows.len() { m.ix = ix; m.scroll.scroll_to_item(ix, ScrollStrategy::Nearest) }
        cx.stop_propagation();
        cx.notify();
    }

    // ---- slider and scroll bar ------------------------------------------------------------

    pub fn slider(&self, id: Id, name: impl Into<SharedString>, on: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.theme();
        let (lo, hi, step) = self.range(id);
        let now = self.number(id);
        let part = if hi > lo { ((now - lo) / (hi - lo)).clamp(0., 1.) as f32 } else { 0. };
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (at, me) = (place.clone(), cx.entity().downgrade());
        let to = move |x: Pixels, b: Bounds<Pixels>| lo + (hi - lo) * ((x - b.left()) / b.size.width).clamp(0., 1.) as f64;
        let drag = canvas(move |b, _, _| at.set(b), move |b, _, window, _| {
            // Listen on the whole window, so a drag can leave the slider.
            let w = me.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| if phase == DispatchPhase::Bubble {
                w.update(cx, |w, cx| if w.drag == Some(id) { if e.pressed_button.is_none() { w.drag = None } else { w.set_number(id, to(e.position.x, b), cx) } }).ok();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| { me.update(cx, |w, _| w.drag = None).ok(); });
        }).absolute().size_full();
        let handle = self.handle(id, cx);
        let bar = div().id(id).role(Role::Slider).aria_label(name).aria_numeric_value(now).aria_min_numeric_value(lo).aria_max_numeric_value(hi).relative().w_full().h(px(36.)).flex().items_center()
            .child(div().absolute().w_full().h(px(5.)).rounded_full().bg(t.line))
            .child(div().absolute().w(relative(part)).h(px(5.)).rounded_full().bg(t.accent))
            .child(div().absolute().left(relative(part)).ml(px(-8.)).size(px(16.)).rounded_full().bg(t.accent).when(handle.is_focused(window), |d| d.shadow(vec![ring(t)])))
            .child(drag);
        if !on { return bar.opacity(0.5) }
        bar.track_focus(&handle).cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(move |w, e: &MouseDownEvent, window, cx| { window.focus(&w.handle(id, cx), cx); w.drag = Some(id); w.set_number(id, to(e.position.x, place.get()), cx) }))
            .on_key_down(cx.listener(move |w, e: &KeyDownEvent, _, cx| {
                if e.keystroke.modifiers.control || e.keystroke.modifiers.alt { return }
                let now = w.number(id);
                let v = match e.keystroke.key.as_str() { "left" | "down" => now - step, "right" | "up" => now + step, "pageup" => now + 5. * step, "pagedown" => now - 5. * step, "home" => lo, "end" => hi, _ => return };
                w.set_number(id, v, cx);
                cx.stop_propagation();
            }))
    }

    /// A thin bar at the right side. Put it in a `relative` parent, after the part that scrolls.
    pub fn scroll_bar(&self, id: Id, roll: Roll, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, me) = (self.theme(), cx.entity().downgrade());
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let (y, max, view) = roll.now();
            if max < px(2.) || view <= px(0.) { return }
            let high = (b.size.height * (view / (view + max))).max(px(28.));
            let room = b.size.height - high;
            let thumb = Bounds::new(point(b.right() - px(9.), b.top() + room * (y / max).clamp(0., 1.)), size(px(6.), high));
            window.paint_quad(fill(thumb, t.muted.opacity(0.45)).corner_radii(px(3.)));
            let to = move |m: Pixels| max * ((m - b.top() - high / 2.) / room).clamp(0., 1.);
            let (w, r) = (me.clone(), roll.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| if phase == DispatchPhase::Capture && e.button == MouseButton::Left && e.position.x > b.right() - px(12.) && b.contains(&e.position) {
                w.update(cx, |w, cx| { w.drag = Some(id); if !thumb.contains(&e.position) { r.to(to(e.position.y)) } cx.notify() }).ok();
                cx.stop_propagation();
            });
            let (w, r) = (me.clone(), roll.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
                w.update(cx, |w, cx| if w.drag == Some(id) { if e.pressed_button.is_none() { w.drag = None } else { r.to(to(e.position.y)); cx.notify() } }).ok();
            });
            let w = me.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| { w.update(cx, |w, _| w.drag = None).ok(); });
        }).absolute().top_0().right_0().w(px(12.)).h_full()
    }
    /// A page that scrolls, with its bar.
    pub fn page(&self, id: Id, body: Div, cx: &mut Context<Self>) -> Div {
        let h = self.scroll(id);
        div().relative().flex_1().min_h_0().child(body.id(id).size_full().pr(px(14.)).overflow_y_scroll().track_scroll(&h)).child(self.scroll_bar(id, Roll::Page(h), cx))
    }

    // ---- text box -------------------------------------------------------------------------

    pub fn field(&mut self, id: Id, place: &str, hidden: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<Input> {
        if let Some(f) = self.fields.get(id) { return f.clone() }
        let f = cx.new(|cx| Input::new(place.to_string(), hidden, cx));
        cx.subscribe_in(&f, window, move |w, _, e: &Typed, window, cx| match e {
            Typed::Change(t) => w.typed(id, t.clone(), window, cx),
            Typed::Enter => w.entered(id, window, cx),
            Typed::Escape => w.escaped(id, window, cx),
        }).detach();
        let h = f.read(cx).focus.clone();
        cx.on_focus_out(&h, window, move |w, _, _, cx| w.left(id, cx)).detach();
        self.fields.insert(id, f.clone());
        f
    }
    pub fn field_text(&self, id: Id, cx: &App) -> String { self.fields.get(id).map_or(String::new(), |f| f.read(cx).text().to_string()) }
    pub fn field_set(&self, id: Id, text: &str, cx: &mut Context<Self>) { if let Some(f) = self.fields.get(id) { f.update(cx, |f, cx| f.set(text, cx)) } }
    /// The text box with its frame. Give it a width.
    pub fn text_box(&mut self, id: Id, place: &str, hidden: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (t, f) = (self.theme(), self.field(id, place, hidden, window, cx));
        let on = f.read(cx).focus.is_focused(window);
        div().h(px(34.)).px(px(10.)).rounded(px(8.)).border_1().border_color(if on { t.accent } else { t.line }).bg(t.field).overflow_hidden().child(f)
    }

    // ---- box of many lines ----------------------------------------------------------------

    /// A box of many lines. When the name is a setting, the box holds its value.
    pub fn area(&mut self, id: Id, place: &'static str, height: f32, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.areas.contains_key(id) { let start = self.row_value(id); self.area_set(id, &start, cx) }
        let (t, a) = (self.theme(), &self.areas[id]);
        let on = a.ed.read(cx).focus_handle(cx).is_focused(window);
        div().id(id).relative().h(px(height)).rounded(px(8.)).border_1().border_color(if on { t.accent } else { t.line }).bg(t.field).overflow_hidden().line_height(px(21.))
            .when(a.text.is_empty(), |d| d.child(div().absolute().left(px(10.)).top(px(7.)).text_color(t.muted).child(place)))
            .child(gpdoc::EditorSurface::new(&a.ed).layout(|d| div().w_full().px(px(10.)).py(px(7.)).child(d)))
    }
    pub fn area_text(&self, id: Id) -> &str { self.areas.get(id).map_or("", |a| &a.text) }
    pub fn area_set(&mut self, id: Id, text: &str, cx: &mut Context<Self>) {
        let ed = crate::doc::open_plain(text, cx);
        cx.observe(&ed, move |w, ed, cx| {
            cx.notify();
            let Some(a) = w.areas.get_mut(id).filter(|a| a.ed == ed) else { return };
            let r = ed.read(cx).editor().revision();
            if a.revision == r { return }
            let text = crate::doc::plain_text(ed.read(cx));
            a.revision = r;
            if a.text == text { return }
            a.text = text.clone();
            if let Some(r) = crate::rows::find(id) { w.put(r, json!(text), cx) }
        }).detach();
        let revision = ed.read(cx).editor().revision();
        self.areas.insert(id, Area { ed, revision, text: text.to_string() });
        cx.notify();
    }

    // ---- question and message -------------------------------------------------------------

    /// Ask before an action. With `field`, the user types a value and `act` gets it.
    #[allow(clippy::too_many_arguments)]
    pub fn ask(&mut self, title: impl Into<String>, text: impl Into<String>, yes: impl Into<String>, field: Option<&str>, window: &mut Window, cx: &mut Context<Self>, act: impl FnOnce(&mut Win, String, &mut Window, &mut Context<Win>) + 'static) {
        self.menu = None;
        let before = window.focused(cx);
        let f = self.field("ask", "", false, window, cx);
        f.update(cx, |f, cx| { f.set(field.unwrap_or(""), cx); f.select_all(cx) });
        self.ask = Some(Ask { title: title.into(), text: text.into(), yes: yes.into(), field: field.is_some(), act: Box::new(act), before });
        window.focus(&if field.is_some() { f.read(cx).focus.clone() } else { self.handle("ask-no", cx) }, cx);
        cx.notify();
    }
    pub fn ask_done(&mut self, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field_text("ask", cx).trim().to_string();
        if yes && text.is_empty() && self.ask.as_ref().is_some_and(|a| a.field) { return }
        let Some(a) = self.ask.take() else { return };
        window.focus(&a.before.unwrap_or_else(|| self.at_root.clone()), cx);
        if yes { (a.act)(self, text, window, cx) }
        cx.notify();
    }
    /// The question on the screen, for a check.
    pub fn asks(&self) -> Option<String> { self.ask.as_ref().map(|a| format!("{} | {} | {}", a.title, a.text, a.yes)) }
    pub fn ask_box(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = self.theme();
        let a = self.ask.as_ref()?;
        let (title, text, yes, field) = (a.title.clone(), a.text.clone(), a.yes.clone(), a.field);
        let field = field.then(|| self.text_box("ask", "", false, window, cx));
        let no = self.handle("ask-no", cx);
        let look = no.is_focused(window);
        Some(deferred(div().id("shade").occlude().absolute().size_full().top_0().left_0().bg(rgba(0x00000066)).flex().items_center().justify_center()
            .child(card(t).id("ask").role(Role::AlertDialog).aria_label(title.clone()).w(px(460.)).p(px(18.)).shadow_lg().flex().flex_col().gap(px(12.))
                .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(title)).when(!text.is_empty(), |d| d.child(div().child(text))).children(field)
                .child(div().flex().justify_end().gap(px(8.))
                    .child(button(t, "ask-no", "Cancel", Look::Plain, true).track_focus(&no).when(look, |b| b.border_color(t.accent).shadow(vec![ring(t)])).on_click(cx.listener(|w, _, window, cx| w.ask_done(false, window, cx))))
                    .child(button(t, "ask-yes", yes, Look::Main, true).on_click(cx.listener(|w, _, window, cx| w.ask_done(true, window, cx)))))
                .on_key_down(cx.listener(|w, e: &KeyDownEvent, window, cx| if e.keystroke.key == "escape" { w.ask_done(false, window, cx); cx.stop_propagation() })))).with_priority(20))
    }

    /// A short message at the bottom. It goes away by itself.
    pub fn tell(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.note = Some(text.into());
        self.note_time = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(7)).await;
            this.update(cx, |w, cx| { w.note = None; cx.notify() }).ok();
        }));
        cx.notify();
    }
    pub fn note_line(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = self.theme();
        let n = self.note.clone()?;
        Some(deferred(div().absolute().bottom(px(16.)).left_0().w_full().flex().justify_center()
            .child(div().id("note").role(Role::Status).aria_label(n.clone()).max_w(px(640.)).px(px(14.)).py(px(8.)).rounded(px(10.)).border_1().border_color(t.accent).bg(t.card).shadow_lg().child(n).on_click(cx.listener(|w, _, _, cx| { w.note = None; cx.notify() })))).with_priority(15))
    }
    /// A title that hides or shows the part below it.
    pub fn fold(&self, id: Id, title: impl Into<SharedString>, cx: &mut Context<Self>) -> (Stateful<Div>, bool) {
        let (t, open, title) = (self.theme(), self.open.contains(id), title.into());
        (div().id(id).role(Role::Button).aria_label(title.clone()).aria_expanded(open).tab_index(10).flex().items_center().gap(px(8.)).py(px(4.)).px(px(4.)).rounded(px(6.)).border_1().border_color(transparent_black()).cursor_pointer().focus_visible(move |s| s.border_color(t.accent))
            .child(div().w(px(12.)).text_size(px(10.)).text_color(t.muted).child(if open { "▼" } else { "▶" })).child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .on_click(cx.listener(move |w, _, _, cx| { if !w.open.remove(id) { w.open.insert(id); } cx.notify() })), open)
    }

    // ---- choices of this window -----------------------------------------------------------

    pub fn theme(&self) -> Theme { theme(self.dark) }
    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) { self.dark = dark; self.keep_local("dark", json!(dark), cx) }
    /// Save a choice that belongs to this window, not to the server.
    pub fn keep_local(&mut self, key: &str, v: Value, cx: &mut Context<Self>) {
        self.local.insert(key.into(), v);
        if let Some(f) = local_file() {
            std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| { let new = f.with_extension("tmp"); std::fs::write(&new, Value::Object(self.local.clone()).to_string())?; std::fs::rename(&new, &f) }).map_err(|e| eprintln!("the choice is not saved: {e}")).ok();
        }
        cx.notify();
    }
}

/// `window.json`. A test window must not change the file of the owner, so the variable gives another folder.
fn local_file() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("SUPERTONIC_WINDOW_DIR").map(std::path::PathBuf::from).or_else(|| Some(std::path::Path::new(&std::env::var_os("LOCALAPPDATA")?).join("Supertonic-Rust")))?;
    Some(dir.join("window.json"))
}
pub fn saved_local() -> Map<String, Value> { local_file().and_then(|f| serde_json::from_str(&std::fs::read_to_string(f).ok()?).ok()).unwrap_or_default() }
