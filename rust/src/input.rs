//! A text box of one line: search, number, name or a hidden key. The drawing follows examples/input.rs of GPUI.
use gpui::{prelude::*, *};
use std::ops::Range;

pub enum Typed { Change(String), Enter, Escape }

pub struct Input {
    pub focus: FocusHandle,
    text: String,
    pub place: SharedString,
    /// Show points in place of letters, and do not copy.
    hidden: bool,
    sel: Range<usize>,
    /// The cursor is at the start of the selection.
    back: bool,
    /// Letters that a dead key or an input method did not finish yet.
    mark: Option<Range<usize>>,
    line: Option<ShapedLine>,
    bounds: Bounds<Pixels>,
    shift: Pixels,
    down: bool,
    undo: Vec<(String, Range<usize>)>,
    redo: Vec<(String, Range<usize>)>,
}
impl EventEmitter<Typed> for Input {}

const DOT: &str = "•";

impl Input {
    pub fn new(place: impl Into<SharedString>, hidden: bool, cx: &mut Context<Self>) -> Self {
        Self { focus: cx.focus_handle().tab_index(10).tab_stop(true), text: String::new(), place: place.into(), hidden, sel: 0..0, back: false, mark: None, line: None, bounds: Bounds::default(), shift: px(0.), down: false, undo: vec![], redo: vec![] }
    }
    pub fn text(&self) -> &str { &self.text }
    /// New text from the program. It sends no event.
    pub fn set(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text == text { return }
        self.text = text.replace(['\n', '\r'], " ");
        self.sel = self.text.len()..self.text.len();
        (self.mark, self.shift, self.back) = (None, px(0.), false);
        self.undo.clear();
        self.redo.clear();
        cx.notify();
    }
    pub fn select_all(&mut self, cx: &mut Context<Self>) { self.sel = 0..self.text.len(); self.back = false; cx.notify() }

    fn cursor(&self) -> usize { if self.back { self.sel.start } else { self.sel.end } }
    fn to_utf16(&self, at: usize) -> usize { self.text[..at].encode_utf16().count() }
    fn from_utf16(&self, at: usize) -> usize {
        let mut n = 0;
        for (i, c) in self.text.char_indices() { if n >= at { return i } n += c.len_utf16() }
        self.text.len()
    }
    fn range16(&self, r: &Range<usize>) -> Range<usize> { self.to_utf16(r.start)..self.to_utf16(r.end) }
    fn range8(&self, r: &Range<usize>) -> Range<usize> { self.from_utf16(r.start)..self.from_utf16(r.end) }
    fn seen(&self, at: usize) -> usize { if self.hidden { self.text[..at].chars().count() * DOT.len() } else { at } }
    fn unseen(&self, at: usize) -> usize { if self.hidden { self.text.char_indices().nth(at / DOT.len()).map_or(self.text.len(), |c| c.0) } else { at } }

    fn step(&self, by: isize, word: bool) -> usize { step(&self.text, self.cursor(), by, word) }
    fn go(&mut self, to: usize, keep: bool, cx: &mut Context<Self>) {
        if keep {
            let other = if self.back { self.sel.end } else { self.sel.start };
            self.back = to < other;
            self.sel = to.min(other)..to.max(other);
        } else { self.sel = to..to; self.back = false }
        self.mark = None;
        cx.notify();
    }
    fn put(&mut self, at: Range<usize>, new: &str, cx: &mut Context<Self>) {
        self.undo.push((self.text.clone(), self.sel.clone()));
        if self.undo.len() > 200 { self.undo.remove(0); }
        self.redo.clear();
        let new = new.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
        self.text.replace_range(at.clone(), &new);
        let end = at.start + new.len();
        (self.sel, self.back, self.mark) = (end..end, false, None);
        cx.emit(Typed::Change(self.text.clone()));
        cx.notify();
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (e.keystroke.key.as_str(), &e.keystroke.modifiers);
        // AltGr is Ctrl+Alt: it types a letter.
        if m.alt || m.platform { return }
        let (word, keep) = (m.control, m.shift);
        let all = self.sel.clone();
        match k {
            "left" => { let to = if !all.is_empty() && !keep && !word { all.start } else { self.step(-1, word) }; self.go(to, keep, cx) }
            "right" => { let to = if !all.is_empty() && !keep && !word { all.end } else { self.step(1, word) }; self.go(to, keep, cx) }
            "home" => self.go(0, keep, cx),
            "end" => self.go(self.text.len(), keep, cx),
            "backspace" | "delete" => {
                let to = if k == "backspace" { self.step(-1, word) } else { self.step(1, word) };
                let r = if all.is_empty() { to.min(all.start)..to.max(all.start) } else { all };
                if !r.is_empty() { self.put(r, "", cx) }
            }
            "a" if word => self.select_all(cx),
            "c" | "x" if word => if !all.is_empty() && !self.hidden {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text[all.clone()].to_string()));
                if k == "x" { self.put(all, "", cx) }
            },
            "v" if word => if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) { self.put(all, t.trim_end_matches(['\r', '\n']), cx) },
            "z" | "y" if word => {
                let undo = k == "z" && !keep;
                let now = (self.text.clone(), self.sel.clone());
                if let Some(old) = if undo { self.undo.pop() } else { self.redo.pop() } {
                    if undo { self.redo.push(now) } else { self.undo.push(now) }
                    (self.text, self.sel) = old;
                    self.mark = None;
                    cx.emit(Typed::Change(self.text.clone()));
                    cx.notify();
                }
            }
            "enter" => cx.emit(Typed::Enter),
            "escape" => cx.emit(Typed::Escape),
            _ => return,
        }
        cx.stop_propagation();
    }
    fn at(&self, x: Pixels) -> usize {
        if self.text.is_empty() { return 0 }
        self.line.as_ref().map_or(0, |l| self.unseen(l.closest_index_for_x(x - self.bounds.left() + self.shift)))
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(&mut self, r: Range<usize>, real: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        if self.hidden { return None }
        let r = self.range8(&r);
        real.replace(self.range16(&r));
        Some(self.text[r].to_string())
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> { Some(UTF16Selection { range: self.range16(&self.sel), reversed: self.back }) }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) { self.sel = self.range8(&r); self.back = false; cx.notify() }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { Some(self.text.encode_utf16().count()) }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> { self.mark.as_ref().map(|r| self.range16(r)) }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) { self.mark = None; cx.notify() }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| self.range8(&r)).or(self.mark.clone()).unwrap_or(self.sel.clone());
        self.put(r, new, cx);
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, sel: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| self.range8(&r)).or(self.mark.clone()).unwrap_or(self.sel.clone());
        let start = r.start;
        self.put(r, new, cx);
        if !new.is_empty() { self.mark = Some(start..start + new.len()) }
        if let Some(s) = sel { let base = self.to_utf16(start); self.sel = self.range8(&(base + s.start..base + s.end)) }
    }
    fn bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let (r, l) = (self.range8(&r), self.line.as_ref()?);
        let x = |i| b.left() + l.x_for_index(self.seen(i)) - self.shift;
        Some(Bounds::from_corners(point(x(r.start), b.top()), point(x(r.end), b.bottom())))
    }
    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { Some(self.to_utf16(self.at(p.x))) }
}

struct Line(Entity<Input>);
impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = ShapedLine;
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut s = Style::default();
        s.size.width = relative(1.).into();
        s.size.height = window.line_height().into();
        (window.request_layout(s, [], cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> ShapedLine {
        let style = window.text_style();
        let (text, color, mark, cursor) = {
            let i = self.0.read(cx);
            let text: SharedString = if i.text.is_empty() { i.place.clone() } else if i.hidden { DOT.repeat(i.text.chars().count()).into() } else { i.text.clone().into() };
            (text, if i.text.is_empty() { style.color.opacity(0.5) } else { style.color }, i.mark.as_ref().map(|m| i.seen(m.start)..i.seen(m.end)), if i.text.is_empty() { 0 } else { i.seen(i.cursor()) })
        };
        let run = |len: usize, under: bool| TextRun { len, font: style.font(), color, background_color: None, underline: under.then(|| UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false }), strikethrough: None };
        let runs: Vec<TextRun> = match mark { Some(m) => vec![run(m.start, false), run(m.end - m.start, true), run(text.len() - m.end, false)], None => vec![run(text.len(), false)] };
        let runs: Vec<TextRun> = runs.into_iter().filter(|r| r.len > 0).collect();
        let line = window.text_system().shape_line(text, style.font_size.to_pixels(window.rem_size()), &runs, None);
        // Keep the cursor inside the box.
        let (x, wide, room) = (line.x_for_index(cursor), line.width(), b.size.width - px(3.));
        self.0.update(cx, |i, _| {
            i.shift = i.shift.min(x).max(x - room).min((wide - room).max(px(0.))).max(px(0.));
            (i.line, i.bounds) = (Some(line.clone()), b);
        });
        line
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), line: &mut ShapedLine, window: &mut Window, cx: &mut App) {
        let (focus, sel, shift, cursor, empty) = { let i = self.0.read(cx); (i.focus.clone(), i.seen(i.sel.start)..i.seen(i.sel.end), i.shift, i.seen(i.cursor()), i.text.is_empty()) };
        window.handle_input(&focus, ElementInputHandler::new(b, self.0.clone()), cx);
        let on = focus.is_focused(window);
        let color = window.text_style().color;
        let x = |i: usize| b.left() + if empty { px(0.) } else { line.x_for_index(i) } - shift;
        if on && !sel.is_empty() { window.paint_quad(fill(Bounds::from_corners(point(x(sel.start), b.top()), point(x(sel.end), b.bottom())), rgba(0x5b78ff66))) }
        line.paint(point(b.left() - shift, b.top()), b.size.height, TextAlign::Left, None, window, cx).ok();
        if on && sel.is_empty() { window.paint_quad(fill(Bounds::new(point(x(cursor), b.top() + px(1.)), size(px(1.5), b.size.height - px(2.))), color)) }
    }
}

impl Focusable for Input { fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() } }
impl Render for Input {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("input").role(Role::TextInput).aria_label(self.place.clone()).size_full().flex().items_center().overflow_hidden().track_focus(&self.focus).cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(|i, e: &MouseDownEvent, window, cx| {
                window.focus(&i.focus.clone(), cx);
                let at = i.at(e.position.x);
                match e.click_count {
                    2 => { i.sel = at..at; i.back = false; let a = i.step(-1, true); let b = i.step(1, true); let word = i.text[a..b].trim_end().len(); i.sel = a..a + word; cx.notify() }
                    3 => i.select_all(cx),
                    _ => { i.go(at, e.modifiers.shift, cx); i.down = true }
                }
            }))
            .on_mouse_move(cx.listener(|i, e: &MouseMoveEvent, _, cx| if i.down { if e.pressed_button.is_none() { i.down = false } else { let at = i.at(e.position.x); i.go(at, true, cx) } }))
            .on_mouse_up(MouseButton::Left, cx.listener(|i, _, _, _| i.down = false))
            .child(Line(cx.entity()))
    }
}

/// Where the cursor goes from `at`: one letter with its accents, or one word.
fn step(text: &str, at: usize, by: isize, word: bool) -> usize {
    let accent = |c: char| ('\u{300}'..='\u{36f}').contains(&c);
    if by < 0 {
        let mut chars = text[..at].char_indices().rev().peekable();
        if word {
            while chars.next_if(|c| !c.1.is_alphanumeric()).is_some() {}
            let mut to = chars.peek().map_or(0, |c| c.0);
            while let Some(c) = chars.next_if(|c| c.1.is_alphanumeric() || accent(c.1)) { to = c.0 }
            return to;
        }
        chars.find(|c| !accent(c.1)).map_or(0, |c| c.0)
    } else {
        let mut chars = text[at..].char_indices().peekable();
        if word {
            while chars.next_if(|c| c.1.is_alphanumeric() || accent(c.1)).is_some() {}
            while chars.next_if(|c| !c.1.is_alphanumeric()).is_some() {}
        } else {
            chars.next();
            while chars.next_if(|c| accent(c.1)).is_some() {}
        }
        chars.peek().map_or(text.len(), |c| at + c.0)
    }
}

#[cfg(test)]
mod tests {
    use super::step;
    #[test]
    fn steps() {
        let t = "Čučoriedky sú žlté";
        assert_eq!(step(t, t.len(), -1, true), "Čučoriedky sú ".len());
        assert_eq!(step(t, 0, 1, false), "Č".len());
        assert_eq!(step(t, 0, 1, true), "Čučoriedky ".len());
        let loose = "a\u{30c}b";
        assert_eq!((step(loose, 0, 1, false), step(loose, 3, -1, false)), (3, 0));
        assert_eq!((step(t, 0, -1, true), step(t, t.len(), 1, true)), (0, t.len()));
    }
}
