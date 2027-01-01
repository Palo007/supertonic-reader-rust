//! The frame of the window: our own top bar, round corners and the glass effect.
//! Windows 10 rounds no corners, so the window is cut to a round shape. Windows 11 does it itself.
use crate::win::Win;
use gpui::{prelude::*, *};
use std::time::Duration;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, System::{LibraryLoader::*, SystemInformation::*, Threading::GetCurrentProcessId}, UI::{Input::KeyboardAndMouse::ReleaseCapture, WindowsAndMessaging::*}};

pub const TITLE: &str = "Supertonic (Rust)";
pub const ROUND: f32 = 12.;
/// Size, scale, maximized, glass: what the frame was made for.
pub type Made = (Size<Pixels>, f32, bool, bool);

/// The window of this program, not of a second copy.
pub fn own_window() -> isize { window_of(TITLE) }
pub fn window_of(title: &str) -> isize {
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let mut h = std::ptr::null_mut();
    unsafe {
        loop {
            h = FindWindowExW(std::ptr::null_mut(), h, std::ptr::null(), title.as_ptr());
            let mut pid = 0;
            if h.is_null() { return 0 }
            GetWindowThreadProcessId(h, &mut pid);
            if pid == GetCurrentProcessId() { return h as isize }
        }
    }
}

/// The picture in the taskbar and in Alt+Tab.
pub fn icons() {
    let (h, small, big) = (own_window() as HWND, crate::desk::icon(16), crate::desk::icon(32));
    unsafe { PostMessageW(h, WM_SETICON, ICON_SMALL as usize, small as isize); PostMessageW(h, WM_SETICON, ICON_BIG as usize, big as isize); }
}

fn build() -> u32 {
    #[link(name = "ntdll")]
    unsafe extern "system" { fn RtlGetVersion(v: *mut OSVERSIONINFOW) -> i32; }
    unsafe { let mut v: OSVERSIONINFOW = std::mem::zeroed(); v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32; RtlGetVersion(&mut v); v.dwBuildNumber }
}

/// Cut the corners. Not when the window fills the screen.
fn cut(hwnd: isize, scale: f32, full: bool) {
    if build() >= 22000 { return }
    unsafe {
        let h = hwnd as HWND;
        if full { SetWindowRgn(h, std::ptr::null_mut(), 1); return }
        let (mut w, mut c, mut o) = (std::mem::zeroed::<RECT>(), std::mem::zeroed::<RECT>(), POINT { x: 0, y: 0 });
        GetWindowRect(h, &mut w);
        GetClientRect(h, &mut c);
        ClientToScreen(h, &mut o);
        let (x, y, d) = (o.x - w.left, o.y - w.top, (ROUND * 2. * scale) as i32);
        SetWindowRgn(h, CreateRoundRectRgn(x, y, x + c.right + 1, y + c.bottom + 1, d, d), 1);
    }
}

/// The light blur of Windows 10. GPUI asks for the "acrylic" one, and with that a window lags behind the mouse.
fn blur(hwnd: isize) {
    if build() >= 22000 { return }
    #[repr(C)] struct Accent { state: u32, flags: u32, color: u32, animation: u32 }
    #[repr(C)] struct Data { attribute: u32, data: *mut Accent, size: usize }
    unsafe {
        let Some(f) = GetProcAddress(GetModuleHandleA(c"user32.dll".as_ptr() as _), c"SetWindowCompositionAttribute".as_ptr() as _) else { return };
        let f: unsafe extern "system" fn(HWND, *mut Data) -> i32 = std::mem::transmute(f);
        let mut a = Accent { state: 3, flags: 0, color: 0, animation: 0 };
        f(hwnd as _, &mut Data { attribute: 0x13, data: &mut a, size: size_of::<Accent>() });
    }
}

impl Win {
    /// Make the frame again when the size, the scale or the glass switch is new.
    pub fn frame_fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now: Made = (window.viewport_size(), window.scale_factor(), window.is_maximized(), self.on("glass"));
        if self.frame == Some(now) { return }
        let glass = self.frame.is_none_or(|f| f.3 != now.3);
        self.frame = Some(now);
        // Later, not in the middle of a picture: Windows sends messages back at once.
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(1)).await;
            if glass { cx.update(|window, _| window.set_background_appearance(if now.3 { WindowBackgroundAppearance::Blurred } else { WindowBackgroundAppearance::Opaque })).ok(); }
            let h = own_window();
            if h == 0 { return }
            if glass && now.3 { blur(h) }
            cut(h, now.1, now.2);
        }).detach();
    }

    /// Minimize, maximize, close. Windows itself does the work of the three areas.
    pub fn frame_buttons(&self, window: &Window) -> Div {
        let t = self.theme();
        let one = |id: &'static str, name: &'static str, sign: &'static str, area, red: bool| div().id(id).role(Role::Button).aria_label(name).window_control_area(area).occlude()
            .flex().items_center().justify_center().w(px(34.)).h(px(28.)).rounded(px(8.)).font_family("Segoe MDL2 Assets").text_size(px(10.)).text_color(t.muted)
            .hover(move |s| if red { s.bg(rgb(0xe5484d)).text_color(rgb(0xffffff)) } else { s.bg(t.hover).text_color(t.fg) }).child(sign);
        let full = window.is_maximized();
        div().flex().flex_none().gap(px(2.)).child(one("winMin", "Minimize", "\u{e921}", WindowControlArea::Min, false))
            .child(one("winMax", if full { "Restore" } else { "Maximize" }, if full { "\u{e923}" } else { "\u{e922}" }, WindowControlArea::Max, false))
            .child(one("winClose", "Close", "\u{e8bb}", WindowControlArea::Close, true))
    }

    /// Thin strips at the edges to pull the window bigger. The cut took away those of Windows.
    pub fn frame_edges(&self, window: &Window) -> Vec<Stateful<Div>> {
        if window.is_maximized() { return vec![] }
        let edge = |id: &'static str, code: u32, cursor: CursorStyle| div().id(id).absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, _, _| unsafe {
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            ReleaseCapture();
            PostMessageW(own_window() as _, WM_NCLBUTTONDOWN, code as usize, ((p.y as u16 as isize) << 16) | p.x as u16 as isize);
        });
        let (thin, corner) = (px(5.), px(16.));
        vec![
            edge("edgeW", HTLEFT, CursorStyle::ResizeLeftRight).left_0().top(corner).bottom(corner).w(thin),
            edge("edgeE", HTRIGHT, CursorStyle::ResizeLeftRight).right_0().top(corner).bottom(corner).w(thin),
            edge("edgeS", HTBOTTOM, CursorStyle::ResizeUpDown).bottom_0().left(corner).right(corner).h(thin),
            edge("edgeSW", HTBOTTOMLEFT, CursorStyle::ResizeUpRightDownLeft).bottom_0().left_0().size(corner),
            edge("edgeSE", HTBOTTOMRIGHT, CursorStyle::ResizeUpLeftDownRight).bottom_0().right_0().size(corner),
        ]
    }
}
