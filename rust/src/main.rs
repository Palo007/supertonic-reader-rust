//! The Supertonic window. The Python server does all text and speech work; see README.md.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod audio;
mod card;
mod check;
mod chrome;
mod clip;
mod desk;
mod doc;
mod html;
mod input;
mod keys;
mod md;
mod parts;
mod files;
mod frame;
mod palette;
mod player;
mod rows;
mod server;
mod stretch;
mod tabs;
mod view;
mod win;
mod words;

use gpui::*;

fn arg(name: &str) -> Option<String> {
    let mut a = std::env::args().skip_while(|a| a != name);
    a.next()?;
    a.next()
}

fn main() {
    let port = arg("--port").or_else(|| std::env::var("SUPERTONIC_PORT").ok()).and_then(|p| p.parse().ok()).or_else(|| server::home().map(|h| h.port)).unwrap_or(7860);
    // A second start only shows the window that is there.
    if !desk::first(port) {
        if arg("--check").is_some() { check::say(serde_json::json!({"error": "this program runs already for this port"})) }
        return;
    }
    let desk = desk::start(port);
    std::thread::spawn(player::sweep);
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_app_quit(|_| { desk::end(); async { view::clean() } }).detach();
        cx.spawn(async move |cx| {
            let hidden = arg("--check").is_none() && parts::saved_local().get("startToTray").is_some_and(|v| v == true);
            let options = cx.update(|cx| WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(980.), px(860.)), cx))),
                window_min_size: Some(size(px(840.), px(640.))),
                titlebar: Some(TitlebarOptions { title: Some(frame::TITLE.into()), appears_transparent: true, ..Default::default() }),
                window_background: WindowBackgroundAppearance::Blurred,
                // GPUI draws a window behind other windows at 30 fps. The word mark needs more.
                inactive_frame_interval: None,
                focus: !hidden,
                show: !hidden,
                ..Default::default()
            });
            let h = cx.update(|cx| cx.open_window(options, move |window, cx| {
                let w = cx.new(|cx| win::Win::new(port, window, cx));
                let close = w.clone();
                window.on_window_should_close(cx, move |window, cx| close.update(cx, |w, cx| {
                    if w.habit("closeToTray") { w.hide(); return false }
                    let yes = w.may_close(window, cx);
                    // Not only this window: the card can be open too.
                    if yes { w.close(); cx.quit() }
                    yes
                }));
                w
            })).await.expect("open the window");
            frame::icons();
            cx.spawn(async move |cx| while let Ok(e) = desk.recv().await { h.update(cx, |w, window, cx| w.on_desk(e, window, cx)).ok(); }).detach();
            let inbox = chrome::inbox(port);
            cx.spawn(async move |cx| while let Ok(mut g) = inbox.recv().await {
                // The text is gone from the server, so it waits here while the window works. The newest one wins.
                while h.read_with(cx, |w, _| w.busy.is_some() || w.offline.is_some()).unwrap_or(false) { cx.background_executor().timer(std::time::Duration::from_millis(200)).await }
                while let Ok(new) = inbox.try_recv() { g = new }
                h.update(cx, |w, _, cx| w.key_read(Some(g), cx)).ok(); }).detach();
            if let Some(file) = arg("--check") { check::run(h, &file, cx).await }
        }).detach();
    });
}
