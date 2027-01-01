//! The tray icon, the hotkeys and "one copy only". Windows ties these to a window and its thread, so a hidden window on its own thread has them.
//! This thread only sends events. All work is done in the window (keys.rs).
use crate::keys::parse;
use std::{cell::RefCell, ptr::null_mut, sync::{OnceLock, atomic::{AtomicIsize, Ordering::SeqCst}}, time::Duration};
use windows_sys::Win32::{Foundation::*, System::{LibraryLoader::GetModuleHandleW, Threading::*}, UI::{Accessibility::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}};

/// The keys that work are not in this list.
pub type Missing = Vec<&'static str>;
pub enum Event {
    Open,
    Quit,
    /// The user minimized the window.
    Small,
    Key(&'static str),
    Keys(Missing),
}

struct Slot { action: &'static str, keys: Option<(u32, u32)>, on: bool }
struct State { slots: Vec<Slot>, told: Option<Missing>, icon: HICON, born: u32 }

const TRAY: u32 = WM_APP + 1;
pub const OPEN: u32 = WM_APP + 2;
const KEYS: u32 = WM_APP + 3;
const BUBBLE: u32 = WM_APP + 4;
const END: u32 = WM_APP + 5;
/// Another program can give a key free at any time.
const AGAIN: u32 = 3000;

static HWND_: AtomicIsize = AtomicIsize::new(0);
static OUT: OnceLock<async_channel::Sender<Event>> = OnceLock::new();
thread_local!(static STATE: RefCell<State> = const { RefCell::new(State { slots: vec![], told: None, icon: null_mut(), born: 0 }) });

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn class(port: u16) -> Vec<u16> { wide(&format!("SupertonicRustDesk-{port}")) }
fn send(e: Event) { if let Some(tx) = OUT.get() { tx.try_send(e).ok(); } }

/// False: this program runs already for this port. Then the other copy shows its window.
pub fn first(port: u16) -> bool {
    unsafe {
        let name = wide(&format!("Local\\SupertonicRust-{port}"));
        // The other copy can still be starting, or it is ending now. Then this one takes its place.
        let (mut left, mut told) = (50, false);
        while left > 0 {
            left -= 1;
            let m = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS { return true } // the mutex stays open until this program ends
            CloseHandle(m);
            let h = FindWindowW(class(port).as_ptr(), std::ptr::null());
            if !told && !h.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(h, OPEN, 0, 0);
                (told, left) = (true, 15);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

pub fn start(port: u16) -> async_channel::Receiver<Event> {
    let (tx, rx) = async_channel::unbounded();
    OUT.set(tx).ok();
    std::thread::Builder::new().name("desk".into()).spawn(move || run(port)).expect("start the tray thread");
    rx
}

fn hwnd() -> HWND { HWND_.load(SeqCst) as HWND }
/// The key combinations by action. The answer comes as `Event::Keys`.
pub fn set_keys(list: Vec<(&'static str, String)>) {
    let p = Box::into_raw(Box::new(list));
    if unsafe { PostMessageW(hwnd(), KEYS, 0, p as isize) } == 0 { drop(unsafe { Box::from_raw(p) }) }
}
/// A short message at the tray icon, for when the window is hidden.
pub fn bubble(text: &str) {
    let p = Box::into_raw(Box::new(text.to_string()));
    if unsafe { PostMessageW(hwnd(), BUBBLE, 0, p as isize) } == 0 { drop(unsafe { Box::from_raw(p) }) }
}
/// Take the icon and the keys away before the program ends.
pub fn end() { unsafe { SendMessageTimeoutW(hwnd(), END, 0, 0, SMTO_ABORTIFHUNG, 1000, null_mut()); } }
/// Self-check: the same message as a click on the icon.
pub fn click() { unsafe { PostMessageW(hwnd(), TRAY, 0, WM_LBUTTONUP as isize); } }

fn run(port: u16) {
    unsafe {
        let (name, inst) = (class(port), GetModuleHandleW(std::ptr::null()));
        let wc = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: inst, lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        STATE.with_borrow_mut(|s| { s.icon = icon(GetSystemMetrics(SM_CXSMICON)); s.born = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });
        // Not a "message only" window: those do not hear that the taskbar was made new.
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), inst, std::ptr::null());
        HWND_.store(h as isize, SeqCst);
        show_icon(h, NIM_ADD, None);
        SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, null_mut(), Some(on_small), GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 { DispatchMessageW(&m); }
    }
}

/// The picture of icon.ico that fits the size.
pub fn icon(size: i32) -> HICON {
    static ICO: &[u8] = include_bytes!("../../window/icon.ico");
    unsafe {
        let at = LookupIconIdFromDirectoryEx(ICO.as_ptr(), 1, size, size, LR_DEFAULTCOLOR) as usize;
        if at == 0 || at >= ICO.len() { return null_mut() }
        CreateIconFromResourceEx(ICO[at..].as_ptr(), (ICO.len() - at) as u32, 1, 0x30000, size, size, LR_DEFAULTCOLOR)
    }
}

fn show_icon(h: HWND, what: u32, bubble: Option<&str>) -> bool {
    unsafe {
        let mut d: NOTIFYICONDATAW = std::mem::zeroed();
        (d.cbSize, d.hWnd, d.uID, d.uFlags, d.uCallbackMessage) = (size_of::<NOTIFYICONDATAW>() as u32, h, 1, NIF_MESSAGE | NIF_ICON | NIF_TIP, TRAY);
        d.hIcon = STATE.with_borrow(|s| s.icon);
        let put = |to: &mut [u16], text: &str| for (a, b) in to.iter_mut().take(200).zip(text.encode_utf16()) { *a = b };
        put(&mut d.szTip, crate::frame::TITLE);
        if let Some(text) = bubble { d.uFlags |= NIF_INFO; d.dwInfoFlags = NIIF_NONE; put(&mut d.szInfoTitle, "Supertonic"); put(&mut d.szInfo, text) }
        Shell_NotifyIconW(what, &d) != 0
    }
}

unsafe extern "system" fn on_small(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) { if h as isize == crate::frame::own_window() { send(Event::Small) } }

/// Take the keys that are not taken yet, and tell the window when something is new.
fn grab(h: HWND) {
    let news = STATE.with_borrow_mut(|s| {
        for (i, k) in s.slots.iter_mut().enumerate().filter(|(_, k)| !k.on) {
            if let Some((mods, key)) = k.keys { k.on = unsafe { RegisterHotKey(h, i as i32, mods | MOD_NOREPEAT, key) } != 0 }
        }
        let missing: Missing = s.slots.iter().filter(|k| !k.on).map(|k| k.action).collect();
        unsafe { if missing.is_empty() { KillTimer(h, 1); } else { SetTimer(h, 1, AGAIN, None); } }
        (s.told.as_ref() != Some(&missing)).then(|| { s.told = Some(missing.clone()); missing })
    });
    if let Some(m) = news { send(Event::Keys(m)) }
}
fn give_back(h: HWND) { STATE.with_borrow_mut(|s| for (i, k) in s.slots.iter_mut().enumerate() { if std::mem::take(&mut k.on) { unsafe { UnregisterHotKey(h, i as i32) }; } }) }

fn menu(h: HWND) {
    unsafe {
        let m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, wide("Open").as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(m, MF_STRING, 2, wide("Quit").as_ptr());
        SetMenuDefaultItem(m, 1, 0);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(h); // or the menu stays open after a click next to it
        let pick = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, h, std::ptr::null());
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(m);
        match pick { 1 => send(Event::Open), 2 => send(Event::Quit), _ => {} }
    }
}

unsafe extern "system" fn on_message(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        TRAY => match l as u32 { WM_LBUTTONUP => send(Event::Open), WM_RBUTTONUP => menu(h), _ => {} },
        OPEN => send(Event::Open),
        WM_HOTKEY => if let Some(a) = STATE.with_borrow(|s| s.slots.get(w).map(|k| k.action)) { send(Event::Key(a)) },
        WM_TIMER => grab(h),
        KEYS => {
            let list = unsafe { *Box::from_raw(l as *mut Vec<(&'static str, String)>) };
            give_back(h);
            STATE.with_borrow_mut(|s| { s.slots = list.into_iter().map(|(action, text)| Slot { action, keys: parse(&text), on: false }).collect(); s.told = None });
            grab(h);
        }
        BUBBLE => { let text = unsafe { *Box::from_raw(l as *mut String) }; show_icon(h, NIM_MODIFY, Some(&text)); }
        END => { give_back(h); show_icon(h, NIM_DELETE, None); unsafe { PostQuitMessage(0) } }
        // After sleep the icon can be gone. A second NIM_ADD does nothing when it is there.
        WM_POWERBROADCAST => { if w as u32 == PBT_APMRESUMEAUTOMATIC { show_icon(h, NIM_ADD, None); grab(h) } return 1 }
        _ if msg != 0 && msg == STATE.with_borrow(|s| s.born) => { show_icon(h, NIM_ADD, None); }
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    }
    0
}
