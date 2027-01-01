//! How the window looks. Colours are the ones of static/index.html.
use crate::{doc::{self, Active, Tool}, md::Kind, parts::*, player::folder, tabs::Tab, win::{Win, lang_name}};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

impl Win {
    fn header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme();
        let chip = |id: &'static str, text: String, color: Rgba, title: String| {
            tip(div().id(id).px(px(10.)).py(px(3.)).rounded_full().border_1().border_color(t.line).bg(t.card).text_size(px(12.)).text_color(color).child(text), t, title)
        };
        let made = self.made_by.to_lowercase();
        let (engine, ecolor, etip) = if made.is_empty() { ("Engine: checking".into(), t.muted, "No sound was made yet.".to_string()) }
            else if made.contains("cache") { ("Engine: cache".to_string(), t.muted, "The last sound was not made: a saved copy was played.".into()) }
            else if made.contains("gpu") { ("Engine: GPU".into(), t.ok, format!("The last sound was made by the graphics card ({}).", self.made_by)) }
            else { ("Engine: CPU".into(), t.muted, format!("The last sound was made by the processor ({}).", self.made_by)) };
        let (keys, kcolor, ktip) = match &self.keys.missing {
            None => ("Hotkeys: not yet", t.muted, "The keys come from the settings on the server.".to_string()),
            Some(m) => {
                let list = |no: bool| crate::keys::ACTIONS.iter().filter(|a| m.contains(a) == no).map(|a| format!("{a}: {}", crate::keys::pretty(&self.key_text(a)))).collect::<Vec<_>>().join(", ");
                match m.len() {
                    0 => ("Hotkeys: on", t.ok, format!("Running. {}", list(false))),
                    4 => ("Hotkeys: taken", t.warn_fg, format!("Another program has these keys, or they are not possible: {}. Close the other Supertonic. This window tries again every 3 seconds.", list(true))),
                    _ => ("Hotkeys: partly on", t.warn_fg, format!("Another program has these keys, or they are not possible: {}. This window tries again every 3 seconds.", list(true))),
                }
            }
        };
        // The name and the free place move the window. A small window has no place for the name.
        let grip = || div().h_full().flex().items_center().window_control_area(WindowControlArea::Drag);
        div().flex().flex_none().items_center().gap(px(8.)).h(px(48.)).pl(px(14.)).pr(px(10.))
            .when(window.viewport_size().width > px(930.), |d| d.child(grip().text_size(px(19.)).font_weight(FontWeight::BOLD).child("Supertonic"))).child(self.tab_bar(cx))
            .child(grip().flex_1())
            .child(chip("engine", engine, ecolor, etip)).child(chip("hotkeys", keys.into(), kcolor, ktip))
            .child(button(t, "theme", if self.dark { "Light" } else { "Dark" }, Look::Small, true).on_click(cx.listener(|w, _, _, cx| { let dark = !w.dark; w.set_dark(dark, cx) })))
            .child(self.frame_buttons(window))
    }

    fn controls(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme();
        let row = div().flex().items_end().gap(px(12.))
            .child(self.select("lang", "Language", true, Some(140.), true, window, cx)).child(self.select("voice", "Voice", true, None, true, window, cx))
            .when(!self.style_list().is_empty(), |d| d.child(self.select("expStyle", "Style", true, Some(120.), true, window, cx)).child(self.select("expPace", "Pace", true, Some(120.), !self.style.is_empty(), window, cx)))
            .child(div().flex().flex_col().gap(px(4.)).w(px(190.)).min_w(px(120.))
                .child(div().flex().justify_between().text_size(px(12.)).text_color(t.muted).child("Speed").child(div().text_color(t.fg).child(format!("{:.2}×", self.speed))))
                .child(div().px(px(8.)).child(self.slider("speed", "Speed", true, window, cx))));
        let small = |s: String| small(t, s);
        let quiet = self.hint.is_empty();
        card(t).flex_none().flex().flex_col().gap(px(6.)).child(row)
            .child(small(if quiet { format!("The hotkey {} reads the marked text of any program, with the same language, voice and speed.", crate::keys::pretty(&self.key_text("speak"))).into() } else { self.hint.clone() }))
            .children(self.google_line().map(small))
            .children(self.speed_help(cx))
    }
    /// Why the speed stops below 3x, and the buttons for ffmpeg.
    pub fn speed_help(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (t, note) = (self.theme(), self.speed_note());
        (!note.is_empty()).then(|| div().flex().flex_wrap().items_center().gap(px(8.)).child(small(t, note))
            .children(self.ffmpeg_offer().map(|(text, on)| { let b = button(t, "ffmpeg", text, Look::Small, on); if on { b.on_click(cx.listener(|w, _, _, cx| w.ffmpeg_go("/api/ffmpeg/install", cx))) } else { b } }))
            .child(button(t, "recheck", "Check again", Look::Small, true).on_click(cx.listener(|w, _, _, cx| w.ffmpeg_go("/api/ffmpeg/recheck", cx)))))
    }

    fn text_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme();
        let Active { bold, italic, code, link, list, quote, heading } = doc::active(self.ed.read(cx));
        let tool = |id: &'static str, text: String, title: &'static str, on: bool, what: Tool| {
            // Mouse down, not click: the text keeps its focus and its selection.
            tip(button(t, id, text, if on { Look::On } else { Look::Small }, true), t, title).aria_label(title)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.ed.update(cx, |e, cx| doc::tool(e, what, window, cx));
                    window.focus(&w.ed.read(cx).focus_handle(cx), cx);
                }))
        };
        let tools = div().flex().flex_wrap().items_center().gap(px(5.))
            .child(div().text_size(px(12.)).text_color(t.muted).pr(px(6.)).child("Text"))
            .child(tool("bold", "B".into(), "Bold (Ctrl+B)", bold, Tool::Bold).font_weight(FontWeight::BOLD))
            .child(tool("italic", "I".into(), "Italic (Ctrl+I)", italic, Tool::Italic).italic())
            .child(tool("heading", if heading > 0 { format!("H{heading}") } else { "H".into() }, "Heading 1, 2, 3, then normal text", heading > 0, Tool::Heading))
            .child(tool("list", "• List".into(), "List with points (Ctrl+Shift+8)", list, Tool::List))
            .child(tool("quote", "❝ Quote".into(), "Quote (Ctrl+Shift+B)", quote, Tool::Quote))
            .child(tool("code", "‹› Code".into(), "Code (Ctrl+E)", code, Tool::Code))
            .child(tip(button(t, "link", "🔗 Link", if link.is_some() { Look::On } else { Look::Small }, true), t, "Link: only http and https")
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()).on_click(cx.listener(|w, _, window, cx| w.link_open(window, cx))));
        let tags: Vec<String> = self.engine()["capabilities"]["tags"].as_array().into_iter().flatten().filter_map(|v| v.as_str().or(v["tag"].as_str()).map(String::from)).collect();
        let empty = self.empty;
        let ed_focus = self.ed.read(cx).focus_handle(cx).is_focused(window);
        let link = self.link.then(|| self.text_box("link", "https://", false, window, cx));
        let edit = div().relative().flex_1().min_h(px(64.)).rounded(px(8.)).border_1().border_color(if ed_focus { t.accent } else { t.line }).bg(t.field).overflow_hidden().text_size(px(15.5)).line_height(px(25.))
            .when(empty, |d| d.child(div().absolute().left(px(14.)).top(px(11.)).text_color(t.muted).child("Type or paste text here…")))
            .child(gpdoc::EditorSurface::new(&self.ed).layout(|d| div().w_full().px(px(14.)).py(px(11.)).child(d)));
        let busy = self.busy;
        let ready = busy.is_none() && self.offline.is_none();
        let speak = button(t, "speak", if busy == Some("Splitting…") { "Splitting…" } else { "Speak" }, Look::Main, ready);
        let sum = button(t, "summarize", if busy == Some("Summarizing…") { "Summarizing…" } else { "Summarize & Speak" }, Look::Plain, ready);
        card(t).flex_1().min_h(px(180.)).flex().flex_col().gap(px(8.)).child(tools)
            .when(!tags.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(5.)).children(tags.into_iter().enumerate().map(|(i, tag)| {
                button(t, ("tag", i), tag.clone(), Look::Small, true).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()).on_click(cx.listener(move |w, _, window, cx| {
                    let node = crate::md::para(vec![serde_json::json!({"type": "text", "text": format!("{tag} ")})]);
                    w.ed.update(cx, |e, cx| doc::insert_nodes(e, vec![node], window, cx));
                    window.focus(&w.ed.read(cx).focus_handle(cx), cx);
                }))
            }))))
            .children(link.map(|b| div().flex().items_center().gap(px(8.)).child(div().text_size(px(13.)).child("Address")).child(b.flex_1())
                .child(button(t, "link-ok", "OK", Look::Small, true).on_click(cx.listener(|w, _, window, cx| w.link_done(true, window, cx))))
                .child(button(t, "link-no", "Cancel", Look::Small, true).on_click(cx.listener(|w, _, window, cx| w.link_done(false, window, cx))))))
            .child(edit)
            .child(div().flex().flex_none().items_center().gap(px(10.))
                .child(if ready { speak.on_click(cx.listener(|w, _, window, cx| w.speak_now(window, cx))) } else { speak })
                .child(if ready { sum.on_click(cx.listener(|w, _, window, cx| w.summarize(false, window, cx))) } else { sum })
                .child(div().text_size(px(12.)).text_color(t.muted).child("Ctrl+Enter reads the text"))
                .child(div().flex_1())
                .children(self.badge.as_ref().map(|b| div().text_size(px(12.)).text_color(t.muted).child(format!("detected: {b}")))))
            .children(self.error.clone().map(|e| div().flex().flex_wrap().items_center().gap(px(8.)).text_size(px(13.)).text_color(t.error).child(e)
                .when(self.too_long, |d| d.child(button(t, "cut", "Summarize the first 50000 characters", Look::Small, ready).text_color(t.fg).on_click(cx.listener(|w, _, window, cx| w.summarize(true, window, cx)))))))
    }

    pub fn speak_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.speak(true, cx);
        window.focus(&self.at_reader, cx);
    }

    fn reader(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = self.theme();
        let r = self.read.as_mut()?;
        // Follow the voice: a new sentence goes to the middle. A long one follows its words, unless the user scrolls.
        let word = r.marked.first().copied().unwrap_or(0);
        if r.seen != (r.idx, word) {
            let new = r.seen.0 != r.idx;
            if new || r.hand_scroll.is_none_or(|h| h.elapsed() > Duration::from_secs(4)) {
                r.seen = (r.idx, word);
                cx.on_next_frame(window, move |w, _, cx| w.follow(new, 3, cx));
            }
        }
        let r = self.read.as_ref()?;
        let n = r.list.len();
        let pp = if !r.playing { "Play" } else if r.waiting { "Waiting…" } else { "Pause" };
        let round = |id: &'static str, text: &'static str, name: &'static str| tip(button(t, id, text, Look::Small, true).font_family("Segoe UI Symbol"), t, name).aria_label(name);
        let bar = div().flex().flex_none().items_center().gap(px(6.))
            .child(div().text_size(px(12.)).text_color(t.muted).pr(px(4.)).child(r.from.clone().unwrap_or_else(|| "Now reading".into())))
            .child(round("prev", "◀◀", "Sentence before (←)").on_click(cx.listener(|w, _, _, cx| w.step(-1, cx))))
            .child(button(t, "pp", pp, Look::Main, true).h(px(30.)).min_w(px(92.)).on_click(cx.listener(|w, _, _, cx| w.toggle(cx))))
            .child(round("next", "▶▶", "Next sentence (→)").on_click(cx.listener(|w, _, _, cx| w.step(1, cx))))
            .child(round("stop", "■", "Stop").on_click(cx.listener(|w, _, _, cx| w.stop(cx))))
            .child(div().pl(px(6.)).text_size(px(13.)).child(format!("sentence {} / {n} · {} ready", (r.idx + 1).min(n), r.ready())))
            .child(div().flex_1())
            .when(!r.detected.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.muted).child(format!("detected: {}", lang_name(&r.detected)))));
        let state = r.scroll.clone();
        let blocks = list(state, cx.processor(move |w, ix, _, cx| w.block(ix, cx))).size_full();
        let done = r.done() && r.ready() > 0;
        let wav = button(t, "wav", if done { "Download WAV" } else { "Download WAV (when all sentences are ready)" }, Look::Small, done);
        let focused = self.at_reader.is_focused(window);
        Some(card(t).flex_1().min_h(px(170.)).flex().flex_col().gap(px(8.)).child(bar)
            .child(div().id("reader").role(Role::Document).aria_label("Now reading").track_focus(&self.at_reader).flex_1().min_h_0().px(px(12.)).py(px(8.)).rounded(px(8.)).border_1().border_color(if focused { t.accent } else { t.line }).bg(t.field)
                .text_size(px(16.)).line_height(px(26.)).child(blocks)
                .on_scroll(cx.listener(|w, _, _, _| if let Some(r) = &mut w.read { r.hand_scroll = Some(Instant::now()) }))
                .on_key_down(cx.listener(|w, e: &KeyDownEvent, _, cx| {
                    let page = |w: &mut Win, by: f32| if let Some(r) = &mut w.read { r.hand_scroll = Some(Instant::now()); let h = r.scroll.viewport_bounds().size.height; r.scroll.scroll_by(h * by) };
                    if e.keystroke.modifiers.modified() { return }
                    match e.keystroke.key.as_str() {
                        "space" => w.toggle(cx), "left" => w.step(-1, cx), "right" => w.step(1, cx),
                        "pageup" => page(w, -0.9), "pagedown" => page(w, 0.9), "up" => page(w, -0.15), "down" => page(w, 0.15),
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify();
                })))
            .child(div().flex().flex_none().items_center().gap(px(10.)).text_size(px(12.)).text_color(t.muted)
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().child("Space pauses · ← → skip sentence · PgUp/PgDn scroll"))
                    .when(self.fence, |d| d.child(div().text_color(t.warn_fg).child("Fenced code blocks were skipped (not spoken).")))
                    .child(div().child(self.saved_wav.clone().unwrap_or_else(|| r.meta()))))
                .child(if done { wav.text_color(t.fg).on_click(cx.listener(|w, _, _, cx| w.save_wav(None, cx))) } else { wav })))
    }

    fn block(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme();
        let Some((r, b)) = self.read.as_ref().and_then(|r| Some((r, r.blocks.get(ix)?.clone()))) else { return div().into_any_element() };
        let mut marks: Vec<(std::ops::Range<usize>, HighlightStyle)> = vec![];
        let mut looks: Vec<_> = b.looks.iter().map(|(at, l)| (at.clone(), HighlightStyle {
            font_weight: l.bold.then_some(FontWeight::BOLD), font_style: l.italic.then_some(FontStyle::Italic),
            background_color: l.code.then_some(t.code.into()), ..Default::default()
        })).collect();
        looks.sort_by_key(|l| l.0.start);
        let mut errors = vec![];
        for s in &b.segs {
            let one = &r.list[s.i];
            let on = s.i == r.idx && (r.playing || r.idx > 0);
            let mut push = |at: std::ops::Range<usize>, word: bool| if !at.is_empty() {
                marks.push((at, if word { HighlightStyle { color: Some(t.accent_fg.into()), background_color: Some(t.accent.into()), ..Default::default() } }
                    else { HighlightStyle { color: if one.bad.is_some() { Some(t.error.into()) } else if one.clip.is_none() && !on { Some(t.muted.into()) } else { None }, background_color: on.then_some(t.seg_on.into()), ..Default::default() } }))
            };
            let mut at = s.range.start;
            if on {
                // Words of one group that stand side by side get one mark.
                let mut hits: Vec<_> = r.marked.iter().filter_map(|k| s.words.get(*k).cloned().flatten()).collect();
                hits.sort_by_key(|h| h.start);
                for h in hits { push(at..h.start.max(at), false); push(h.start.max(at)..h.end, true); at = at.max(h.end) }
            }
            push(at..s.range.end, false);
            if let Some(e) = &one.bad { errors.push(e.clone()) }
        }
        let text = StyledText::new(b.text.clone()).with_highlights(combine_highlights(looks, marks));
        let layout = text.layout().clone();
        if b.segs.iter().any(|s| s.i == r.idx) { self.spoken = Some((ix, layout.clone())) }
        let segs = b.segs.iter().map(|s| (s.i, s.range.clone())).collect::<Vec<_>>();
        let body = div().id(ix).py(px(5.)).cursor_pointer().child(text)
            .children(errors.into_iter().map(|e| div().text_size(px(12.)).text_color(t.error).child(e)))
            .on_click(cx.listener(move |w, e: &ClickEvent, _, cx| {
                let at = layout.index_for_position(e.position()).unwrap_or_else(|near| near);
                if let Some((i, _)) = segs.iter().find(|s| at < s.1.end).or(segs.last()) { w.jump(*i as isize, cx) }
            }));
        match b.kind {
            Kind::Heading(n) => body.pt(px(10.)).font_weight(FontWeight::BOLD).text_size(px([23., 20., 18., 17., 16., 16.][(n as usize).clamp(1, 6) - 1])).line_height(relative(1.4)),
            Kind::Item => body.pl(px(16.)).py(px(2.)),
            Kind::Quote => body.my(px(4.)).pl(px(12.)).border_l_3().border_color(t.line),
            Kind::Para => body,
        }.into_any_element()
    }

    /// Scroll to the spoken place. The list knows the size of a row only after it was drawn, so this can take a few frames.
    fn follow(&mut self, middle: bool, tries: u8, cx: &mut Context<Self>) {
        let Some(r) = &self.read else { return };
        let Some((ix, seg)) = r.blocks.iter().enumerate().find_map(|(ix, b)| Some((ix, b.segs.iter().find(|s| s.i == r.idx)?))) else { return };
        let at = r.marked.first().and_then(|k| seg.words.get(*k).cloned().flatten()).map_or(seg.range.start, |w| if middle { seg.range.start } else { w.start });
        let view = r.scroll.viewport_bounds();
        // GPUI also measures rows outside the view, but does not draw them. Their letters have no place yet, and asking for it panics.
        let drawn = r.scroll.bounds_for_item(ix).is_some_and(|b| b.top() < view.bottom() && b.bottom() > view.top());
        let y = self.spoken.as_ref().filter(|(b, _)| *b == ix && drawn).and_then(|(_, l)| l.position_for_index(at)).map(|p| p.y);
        match y {
            Some(y) => {
                let out = y < view.top() || y + px(30.) > view.bottom();
                if middle || out { r.scroll.scroll_by(y - view.top() - view.size.height * 0.4); cx.notify() }
            }
            None if tries > 0 => {
                r.scroll.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
                cx.notify();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(30)).await;
                    this.update(cx, |w, cx| w.follow(middle, tries - 1, cx)).ok();
                }).detach();
            }
            None => {}
        }
    }
}

impl Render for Win {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.draws += 1;
        self.frame_fit(window, cx);
        let t = self.theme();
        let mut top = div().size_full().flex().flex_col().gap(px(10.)).px(px(12.)).pb(px(12.))
            .child(div().flex_none().mx(px(-12.)).mb(px(-10.)).child(self.header(window, cx)))
            .children(self.offline.clone().or(self.cfg["download"].as_str().map(Into::into)).map(|e| div().flex_none().px(px(12.)).py(px(8.)).rounded(px(8.)).border_1().border_color(t.warn_line).bg(t.warn_bg).text_color(t.warn_fg).text_size(px(13.)).child(e)));
        top = match self.tabs.now {
            Tab::Quick => top.child(self.controls(window, cx)).child(self.text_card(window, cx)).children(self.reader(window, cx)),
            Tab::History => top.child(self.hist_page(window, cx)),
            Tab::Long => top.child(self.long_page(window, cx)),
            Tab::Dict => top.child(self.dict_page(window, cx)),
            Tab::Settings => top.child(self.settings_page(window, cx)),
            Tab::Voices => top.child(self.voices_page(window, cx)),
        };
        let (ask, note, pal) = (self.ask_box(window, cx), self.note_line(cx), self.pal_box(window, cx));
        let back = if self.on("glass") { Rgba { a: if self.dark { 0.68 } else { 0.8 }, ..t.bg } } else { t.bg };
        div().id("root").track_focus(&self.at_root).relative().size_full().bg(back).when(!window.is_maximized(), |d| d.rounded(px(crate::frame::ROUND)).border_1().border_color(t.line)).text_color(t.fg).font_family("Segoe UI").text_size(px(14.)).line_height(px(20.))
            .on_modifiers_changed(cx.listener(|w, e: &ModifiersChangedEvent, _, _| if !e.modifiers.control { w.tab_land() }))
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
                let m = &e.keystroke.modifiers;
                if e.keystroke.key == "tab" && !m.control && !m.alt { if m.shift { window.focus_prev(cx) } else { window.focus_next(cx) } cx.stop_propagation() }
            }))
            .child(top).children(note).children(pal).children(ask).children(self.frame_edges(window))
    }
}

/// Remove the sound files of this window.
pub fn clean() { std::fs::remove_dir_all(folder()).ok(); }
