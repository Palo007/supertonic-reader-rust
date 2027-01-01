//! Self-check: `--check file` runs the lines of a file as if a person used the window, and prints JSON lines.
//! The commands are in `step`; README.md has examples.
use crate::{clip, doc, tabs::TABS, win::Win};
use gpui::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use windows_sys::Win32::{Graphics::Gdi::*, Storage::Xps::*, System::{ProcessStatus::*, Threading::*}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};

type Handle = WindowHandle<Win>;
pub fn say(v: Value) {
    use std::io::Write;
    let line = format!("{v}\n");
    match std::env::var("CHECK_OUT") {
        Ok(f) => { std::fs::OpenOptions::new().create(true).append(true).open(f).and_then(|mut f| f.write_all(line.as_bytes())).ok(); }
        Err(_) => print!("{line}"),
    }
}

pub async fn run(h: Handle, file: &str, cx: &mut AsyncApp) {
    let text = std::fs::read_to_string(file).expect("read the check file");
    let hwnd = crate::frame::own_window();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
        if let Err(e) = step(h, hwnd, cmd, arg, cx).await { say(json!({"cmd": line, "error": e})) }
    }
    cx.update(|cx| cx.quit());
}

async fn step(h: Handle, hwnd: isize, cmd: &str, arg: &str, cx: &mut AsyncApp) -> Result<(), String> {
    let wait = |cx: &mut AsyncApp, ms: u64| cx.background_executor().timer(Duration::from_millis(ms));
    let win = |cx: &mut AsyncApp, f: &mut dyn FnMut(&mut Win, &mut Window, &mut Context<Win>)| h.update(cx, |w, window, cx| f(w, window, cx)).map_err(|e| e.to_string());
    match cmd {
        // Like a click on the X of the window.
        "close" => { unsafe { PostMessageW(hwnd as _, WM_CLOSE, 0, 0) }; wait(cx, 3000).await; say(json!({"error": "the program still runs after close"})) }
        // The hotkeys are off in a check, so a test does not take the keys of the user. keys-on takes those of the settings of the server.
        "keys-on" => { win(cx, &mut |w, _, cx| { w.keys.off = false; w.keys_fit(cx) })?; wait(cx, 400).await }
        "keys-state" => win(cx, &mut |w, _, _| say(json!({"missing": w.keys.missing, "busy": w.keys.busy})))?,
        // key speak | pause | stop | summarize: as if the hotkey was pressed. key say <text>: as if the browser sent the text.
        "key" => match arg.split_once(' ') {
            Some((_, t)) => { let t = t.replace("\\n", "\n"); win(cx, &mut |w, _, cx| w.key_read(Some(clip::Grab { text: t.clone(), ..Default::default() }), cx))? }
            None => { let a = crate::keys::ACTIONS.into_iter().find(|a| *a == arg).ok_or("no such key")?; win(cx, &mut |w, window, cx| w.on_desk(crate::desk::Event::Key(a), window, cx))? }
        },
        "tray" => { match arg { "quit" => win(cx, &mut |w, window, cx| w.on_desk(crate::desk::Event::Quit, window, cx))?, _ => crate::desk::click() } wait(cx, 500).await }
        "trial" => { win(cx, &mut |w, _, cx| w.card_open(true, cx))?; wait(cx, 700).await }
        "minimize" => { unsafe { ShowWindowAsync(hwnd as _, SW_MINIMIZE) }; wait(cx, 700).await }
        // Which window has the focus, what is on the screen, and the card. card <file> also makes a picture of it.
        "card" => {
            let card = crate::frame::window_of(crate::card::TITLE);
            let mut r = unsafe { std::mem::zeroed() };
            let (seen, style) = unsafe { GetWindowRect(card as _, &mut r); (IsWindowVisible(card as _) != 0, GetWindowLongPtrW(card as _, GWL_EXSTYLE)) };
            let front = unsafe { GetForegroundWindow() } as isize;
            let draws = win(cx, &mut |_, _, _| ()).ok().and_then(|_| h.read_with(cx, |w, _| w.card).ok().flatten()).and_then(|c| c.read_with(cx, |c, _| c.draws).ok());
            say(json!({"card": card != 0 && seen, "place": [r.left, r.top, r.right - r.left, r.bottom - r.top], "no_focus": style & WS_EX_NOACTIVATE as isize != 0, "on_top": style & WS_EX_TOPMOST as isize != 0,
                "front": if front == card && card != 0 { "card" } else if front == hwnd { "window" } else { "other" }, "window_shows": unsafe { IsWindowVisible(hwnd as _) != 0 && IsIconic(hwnd as _) == 0 }, "draws": draws}));
            if !arg.is_empty() { shot(card, arg)? }
        }
        "wait" => wait(cx, arg.parse().unwrap_or(500)).await,
        "size" => { let (a, b) = arg.split_once('x').ok_or("size WxH")?; let s = size(px(a.parse().unwrap()), px(b.parse().unwrap())); win(cx, &mut |_, w, _| w.resize(s))?; wait(cx, 300).await }
        // The same path as a real key press inside GPUI.
        "keys" => for k in arg.split(' ') {
            let k = Keystroke::parse(k.to_string().leak()).map_err(|_| format!("bad key {k}"))?;
            AnyWindowHandle::from(h).update(cx, |_, w, cx| { w.dispatch_keystroke(k.clone(), cx); w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: k }), cx); }).map_err(|e| e.to_string())?;
            wait(cx, 40).await;
        },
        // Windows key messages through the Slovak keyboard layout, with dead keys and AltGr.
        "type" => { type_slovak(hwnd, arg, cx).await?; wait(cx, 200).await }
        "paste" => { AnyWindowHandle::from(h).update(cx, |_, w, cx| w.dispatch_keystroke(Keystroke::parse("ctrl-v").unwrap(), cx)).map_err(|e| e.to_string())?; wait(cx, 300).await }
        "clip-html" => say(json!({"clip_html_bytes": clip::read_html(clip::QUICK).map(|h| h.len())})),
        "text" => { let t = arg.replace("\\n", "\n"); win(cx, &mut |w, window, cx| w.ed.update(cx, |e, cx| doc::set_text(e, &t, window, cx)))? }
        "file" => { let t = std::fs::read_to_string(arg).map_err(|e| e.to_string())?; win(cx, &mut |w, window, cx| w.ed.update(cx, |e, cx| doc::set_text(e, &t, window, cx)))? }
        "clear" => win(cx, &mut |w, window, cx| w.ed.update(cx, |e, cx| doc::set_text(e, "", window, cx)))?,
        "doc" => win(cx, &mut |w, _, cx| say(json!({"doc": doc::json_of(w.ed.read(cx)), "markdown": doc::markdown(w.ed.read(cx)).0})))?,
        "markdown" => win(cx, &mut |w, _, cx| say(json!({"markdown": doc::markdown(w.ed.read(cx)).0})))?,
        "lang" | "voice" | "style" | "pace" => { let (which, v) = (id_of(cmd), arg.to_string()); win(cx, &mut |w, _, cx| w.choose(which, v.clone(), cx))? }
        // Any list, slider or text box by its name: set sumLength percent
        "choose" => { let (id, v) = arg.split_once(' ').unwrap_or((arg, "")); let id = id_of(id); win(cx, &mut |w, _, cx| w.choose(id, v.to_string(), cx))? }
        "number" => { let (id, v) = arg.split_once(' ').ok_or("number id value")?; let id = id_of(id); win(cx, &mut |w, _, cx| w.set_number(id, v.parse().unwrap(), cx))? }
        "focus" => { let id = id_of(arg); win(cx, &mut |w, window, cx| { let h = w.fields.get(id).map(|f| f.read(cx).focus.clone()).unwrap_or_else(|| w.handle(id, cx)); window.focus(&h, cx) })?; wait(cx, 100).await }
        // fill <box> <text>: the text goes in the box as if the user typed it.
        "fill" => { let (id, t) = arg.split_once(' ').unwrap_or((arg, "")); let id = id_of(id); win(cx, &mut |w, window, cx| { let f = w.field(id, "", false, window, cx); f.update(cx, |f, cx| f.set(t, cx)); let h = f.read(cx).focus.clone(); window.focus(&h, cx); cx.notify() })?; wait(cx, 100).await }
        "field" => { let id = id_of(arg); win(cx, &mut |w, _, cx| say(json!({"field": arg, "text": w.field_text(id, cx)})))? }
        "tab" => { let to = TABS.iter().find(|t| t.1 == arg).ok_or("no such tab")?.0; win(cx, &mut |w, window, cx| w.tab_go(to, window, cx))?; wait(cx, 300).await }
        "open" => { let which = id_of(arg); win(cx, &mut |w, window, cx| w.menu_open(which, window, cx))? }
        "pick" => { let p = arg.to_string(); win(cx, &mut |w, _, _| w.pick = Some(p.clone().into()))? }
        // set <row> <json>: the same call as every control of a setting
        "set" => { let (id, v) = arg.split_once(' ').ok_or("set row json")?; let r = crate::rows::find(id).ok_or("no such setting")?; let v: Value = serde_json::from_str(v).map_err(|e| e.to_string())?; win(cx, &mut |w, _, cx| w.put(r, v.clone(), cx))? }
        // Every value that is not a key.
        "rows" => win(cx, &mut |w, _, _| say(json!({"rows": crate::rows::all().map(|r| (r.id.to_string(), if r.kind == crate::rows::Kind::Key { json!(w.shown(r)) } else { w.get(r) })).collect::<serde_json::Map<_, _>>(), "changed": crate::rows::all().filter(|r| w.changed(r)).map(|r| r.id).collect::<Vec<_>>(), "note": w.note})))?,
        "dict" => win(cx, &mut |w, _, _| say(json!({"dict": w.dict.entries.len(), "loaded": w.dict.loaded, "on": w.dict.on(), "error": w.dict.error, "note": w.note, "hears": w.ear.now, "words": w.dict_rows().iter().map(|r| r["word"].clone()).collect::<Vec<_>>()})))?,
        "jobs" => win(cx, &mut |w, _, cx| say(json!({"jobs": w.long.jobs.iter().map(|j| format!("{} {} {}/{} {}s {}", j["name"], j["status"], j["done"], j["total"], j["audio_seconds"], j["voice"])).collect::<Vec<_>>(), "error": w.long.error, "note": w.note, "name": w.field_text("jname", cx), "text": w.area_text("ltext").chars().count()})))?,
        // The close button of the window, as if this window started the server.
        "try-close" => win(cx, &mut |w, window, cx| { w.long.owns = arg == "own"; say(json!({"may_close": w.may_close(window, cx), "asks": w.ask.is_some()})) })?,
        "until-jobs" => { let end = Instant::now() + Duration::from_secs(arg.parse().unwrap_or(60)); loop { let mut n = 0; win(cx, &mut |w, _, _| n = w.long.jobs.iter().filter(|j| crate::tabs::long::busy(j)).count())?; if n == 0 { break } if Instant::now() > end { return Err("jobs still run".into()) } wait(cx, 200).await } }
        // drop x,y path
        "drop" => {
            let (at, path) = arg.split_once(' ').ok_or("drop x,y path")?;
            let (x, y) = at.split_once(',').ok_or("drop x,y path")?;
            let position = point(px(x.parse().unwrap()), px(y.parse().unwrap()));
            for e in [FileDropEvent::Entered { position, paths: ExternalPaths([std::path::PathBuf::from(path)].into_iter().collect()) }, FileDropEvent::Pending { position }, FileDropEvent::Submit { position }] {
                AnyWindowHandle::from(h).update(cx, |_, w, cx| { w.dispatch_event(PlatformInput::FileDrop(e), cx); }).map_err(|e| e.to_string())?;
                wait(cx, 60).await;
            }
        }
        "history" => win(cx, &mut |w, _, _| say(json!({"n": w.hist.items.len(), "error": w.hist.error, "first": w.hist.items.first().map(|i| i["text"].as_str().unwrap_or("").chars().take(60).collect::<String>()), "tiles": w.tiles(), "days": w.daily().len(), "newest_day": w.daily().first()})))?,
        "play-entry" => { let (n, result) = arg.split_once(' ').unwrap_or((arg, "")); let n: usize = n.parse().unwrap(); win(cx, &mut |w, window, cx| { let it = w.hist.items[n].clone(); w.hist_play(&it, result == "result", window, cx) })? }
        "speed" => win(cx, &mut |w, _, cx| w.set_speed(arg.parse().unwrap(), cx))?,
        "dark" => win(cx, &mut |w, _, cx| w.set_dark(arg == "on", cx))?,
        "speak" => win(cx, &mut |w, window, cx| w.speak_now(window, cx))?,
        "summarize" => { let cut = arg == "cut"; win(cx, &mut |w, window, cx| w.summarize(cut, window, cx))? },
        "toggle" => win(cx, &mut |w, _, cx| w.toggle(cx))?,
        "stop" => win(cx, &mut |w, _, cx| w.stop(cx))?,
        "wav" => win(cx, &mut |w, _, cx| { w.save_wav(Some(arg), cx); say(json!({"wav": w.saved_wav})) })?,
        "jump" => win(cx, &mut |w, _, cx| w.jump(arg.parse().unwrap(), cx))?,
        "state" => win(cx, &mut |w, _, _| say(state(w)))?,
        "options" => win(cx, &mut |w, _, _| say(json!({"options": w.options("voice").iter().map(|o| o.1.clone()).collect::<Vec<_>>()})))?,
        // until sound|end|ready <seconds>
        "until" => {
            let (what, secs) = arg.split_once(' ').unwrap_or((arg, "60"));
            let end = Instant::now() + Duration::from_secs(secs.parse().unwrap_or(60));
            loop {
                let ok = h.update(cx, |w, _, _| {
                    let media = w.audio.status().media;
                    match (&w.read, what) {
                        _ if w.busy.is_some() => false,
                        (Some(r), "sound") => r.playing && !r.waiting && media > 0.05,
                        (Some(r), "end") => !r.playing,
                        (Some(r), "ready") => r.done(),
                        (_, "online") => w.offline.is_none(),
                        _ => false,
                    }
                }).map_err(|e| e.to_string())?;
                if ok { break }
                if Instant::now() > end { return Err(format!("not {what} in {secs} s")) }
                wait(cx, 20).await;
            }
        }
        "trace" => win(cx, &mut |w, _, _| w.trace = Some(vec![]))?,
        // The marks, with the word on the screen and how late the mark is against the word time.
        "trace-out" => win(cx, &mut |w, _, _| { let log = w.trace.take().unwrap_or_default(); say(json!({"trace": w.lateness(&log)})) })?,
        "mem" => say(json!({"mem": arg, "mb": mem()})),
        // Memory each second, for a long read.
        "watch" => {
            let (mut top, mut sum, mut n) = ((0f64, 0f64), (0f64, 0f64), 0);
            let secs: u64 = arg.parse().unwrap_or(60);
            for _ in 0..secs { let m = mem(); top = (top.0.max(m.0), top.1.max(m.1)); sum = (sum.0 + m.0, sum.1 + m.1); n += 1; wait(cx, 1000).await }
            say(json!({"seconds": secs, "working_set_mb": {"mean": sum.0 / n as f64, "max": top.0}, "private_mb": {"mean": sum.1 / n as f64, "max": top.1}}));
        }
        "voices" => win(cx, &mut |w, _, _| say(json!({"voices": w.voc_counts(), "menu": w.options("voice").len(), "voice": w.voice, "busy": w.down_busy(), "note": w.note, "ask": w.asks()})))?,
        "until-down" => { let end = Instant::now() + Duration::from_secs(arg.parse().unwrap_or(60)); loop { let mut b = false; win(cx, &mut |w, _, _| b = w.down_busy())?; if !b { break } if Instant::now() > end { return Err("the download still runs".into()) } wait(cx, 200).await } }
        // roll x,y secs: turn the wheel at each picture, and say how long the pictures took
        "roll" => {
            let (at, n) = arg.split_once(' ').ok_or("roll x,y seconds")?;
            let (x, y) = at.split_once(',').ok_or("roll x,y seconds")?;
            let (at, secs) = (point(px(x.parse().unwrap()), px(y.parse().unwrap())), n.parse::<u64>().unwrap());
            fn next(at: Point<Pixels>, end: Instant, log: std::rc::Rc<std::cell::RefCell<Vec<Instant>>>, w: &mut Window) {
                w.on_next_frame(move |w, cx| {
                    log.borrow_mut().push(Instant::now());
                    if Instant::now() > end { return }
                    let down = log.borrow().len() % 400 < 200;
                    next(at, end, log, w);
                    // Not inside the picture itself: the wheel event needs the window for itself.
                    w.defer(cx, move |w, cx| { w.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Lines(point(0., if down { -3. } else { 3. })), ..Default::default() }), cx); });
                });
            }
            let log = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
            let l = log.clone();
            win(cx, &mut |_, window, cx| { next(at, Instant::now() + Duration::from_secs(secs), l.clone(), window); cx.notify() })?;
            wait(cx, secs * 1000 + 300).await;
            let mut ms: Vec<f64> = log.borrow().windows(2).map(|w| (w[1] - w[0]).as_secs_f64() * 1000.).collect();
            ms.sort_by(f64::total_cmp);
            if ms.is_empty() { return Err("no pictures".into()) }
            say(json!({"pictures": ms.len(), "mean_ms": ms.iter().sum::<f64>() / ms.len() as f64, "p99_ms": ms[ms.len() * 99 / 100], "max_ms": ms[ms.len() - 1], "over_33_ms": ms.iter().filter(|m| **m > 33.).count()}));
        }
        // Mouse, in window points: click 100,200 | drag 100,200 300,200
        // wheel x,y lines: minus goes down
        "wheel" => {
            let (at, n) = arg.split_once(' ').ok_or("wheel x,y lines")?;
            let (x, y) = at.split_once(',').ok_or("wheel x,y lines")?;
            let e = ScrollEvent { position: point(px(x.parse().unwrap()), px(y.parse().unwrap())), delta: ScrollDelta::Lines(point(0., n.parse().unwrap())), ..Default::default() };
            AnyWindowHandle::from(h).update(cx, |_, w, cx| { w.dispatch_event(PlatformInput::Scroll(e), cx); }).map_err(|e| e.to_string())?;
            wait(cx, 150).await;
        }
        "click" | "drag" => {
            let at: Vec<Point<Pixels>> = arg.split(' ').filter_map(|p| { let (x, y) = p.split_once(',')?; Some(point(px(x.parse().ok()?), px(y.parse().ok()?))) }).collect();
            let (a, b) = (*at.first().ok_or("no point")?, *at.last().unwrap());
            let any = AnyWindowHandle::from(h);
            let mut send = |e: PlatformInput| any.update(cx, |_, w, cx| { w.dispatch_event(e, cx); }).map_err(|e| e.to_string());
            send(PlatformInput::MouseMove(MouseMoveEvent { position: a, pressed_button: None, modifiers: Default::default() }))?;
            send(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: a, modifiers: Default::default(), click_count: 1, first_mouse: false }))?;
            for i in 1..=8 { if a != b { send(PlatformInput::MouseMove(MouseMoveEvent { position: a + (b - a) * (i as f32 / 8.), pressed_button: Some(MouseButton::Left), modifiers: Default::default() }))? } }
            send(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: b, modifiers: Default::default(), click_count: 1 }))?;
            wait(cx, 150).await;
        }
        "shot" => { wait(cx, 150).await; shot(hwnd, arg)? }
        _ => return Err("no such command".into()),
    }
    Ok(())
}

fn id_of(s: &str) -> &'static str { match s { "style" => "expStyle", "pace" => "expPace", _ => s.to_string().leak() } }

fn state(w: &Win) -> Value {
    let st = w.audio.status();
    json!({"tab": format!("{:?}", w.tabs.now), "note": w.note, "voice": w.voice, "lang": w.lang, "speed": w.speed, "hint": w.hint, "badge": w.badge, "error": w.error, "offline": w.offline, "download": w.cfg["download"], "engine": w.made_by, "sound": {"media": st.media, "heard": st.heard, "length": st.length}, "draws": w.draws,
        "read": w.read.as_ref().map(|r| json!({"idx": r.idx, "n": r.list.len(), "ready": r.ready(), "failed": r.failed(), "playing": r.playing, "waiting": r.waiting, "marked": r.marked, "meta": r.meta(),
            "voices": r.list.iter().map(|s| s.voice.clone()).collect::<std::collections::BTreeSet<_>>()}))})
}

/// (working set, private) in MB.
fn mem() -> (f64, f64) {
    unsafe {
        let mut p: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        p.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut p as *mut _ as *mut _, p.cb);
        (p.WorkingSetSize as f64 / 1048576., p.PrivateUsage as f64 / 1048576.)
    }
}

/// Types like a person at a Slovak keyboard: `´` and `ˇ` are dead keys, `@` and `#` need AltGr.
async fn type_slovak(hwnd: isize, text: &str, cx: &mut AsyncApp) -> Result<(), String> {
    let name: Vec<u16> = "0001041b\0".encode_utf16().collect();
    let old = unsafe { GetKeyboardLayout(0) } as isize;
    let layout = unsafe { LoadKeyboardLayoutW(name.as_ptr(), KLF_NOTELLSHELL) } as isize;
    if layout & 0xffff != 0x041b { return Err("the Slovak layout is not here".into()) }
    for c in text.chars() {
        let s = unsafe { VkKeyScanExW(c as u16, layout as _) };
        if s == -1 { say(json!({"no_key_for": c.to_string()})); continue }
        let (vk, mods) = ((s & 255) as u32, s >> 8);
        let code = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, layout as _) };
        let mut keys = [0u8; 256];
        for (bit, ks) in [(1, &[VK_SHIFT, VK_LSHIFT][..]), (2, &[VK_CONTROL, VK_LCONTROL]), (4, &[VK_MENU, VK_RMENU])] { if mods & bit != 0 { for k in ks { keys[*k as usize] = 0x80 } } }
        // The modifier state must hold until the window has read the message.
        unsafe { ActivateKeyboardLayout(layout as _, 0); SetKeyboardState(keys.as_ptr()); PostMessageW(hwnd as _, WM_KEYDOWN, vk as usize, (1 | code << 16) as isize) };
        cx.background_executor().timer(Duration::from_millis(25)).await;
        unsafe { SetKeyboardState([0u8; 256].as_ptr()); PostMessageW(hwnd as _, WM_KEYUP, vk as usize, (1u32 | code << 16 | 3 << 30) as isize) };
        cx.background_executor().timer(Duration::from_millis(10)).await;
    }
    unsafe { ActivateKeyboardLayout(old as _, 0) };
    Ok(())
}

/// A picture of the window, also when other windows cover it.
fn shot(hwnd: isize, file: &str) -> Result<(), String> {
    unsafe {
        let mut r = std::mem::zeroed();
        GetWindowRect(hwnd as _, &mut r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        SelectObject(dc, bmp as _);
        PrintWindow(hwnd as _, dc, 2);
        GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
        let mut out = b"BM".to_vec();
        for n in [54 + px.len() as u32, 0, 54, 40, w as u32, (-h) as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] { out.extend(n.to_le_bytes()) }
        out.extend(px);
        DeleteObject(bmp as _); DeleteDC(dc); ReleaseDC(std::ptr::null_mut(), screen);
        std::fs::write(file, out).map_err(|e| e.to_string())
    }
}
