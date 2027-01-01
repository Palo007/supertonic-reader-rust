//! The Windows clipboard: the "HTML Format" (GPUI gives plain text only), and the marked text of the program in front.
use std::time::{Duration, Instant};
use windows_sys::Win32::{System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT}, UI::Input::KeyboardAndMouse::*};

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn html_format() -> u32 { unsafe { RegisterClipboardFormatW(wide("HTML Format").as_ptr()) } }

/// The nap for the window, which must not wait, and for a background thread.
pub const QUICK: u64 = 5;
pub const PATIENT: u64 = 50;

struct Open;
impl Open {
    /// Another program can hold the clipboard for a moment, so try ten times, with a nap in ms between.
    fn new(nap: u64) -> Option<Self> {
        (0..10).find_map(|_| {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 { return Some(Open) }
            std::thread::sleep(std::time::Duration::from_millis(nap));
            None
        })
    }
}
impl Drop for Open { fn drop(&mut self) { unsafe { CloseClipboard() }; } }

/// The bytes of one format.
fn read(format: u32, nap: u64) -> Option<Vec<u8>> {
    if unsafe { IsClipboardFormatAvailable(format) } == 0 { return None }
    let _open = Open::new(nap)?;
    unsafe {
        let h = GetClipboardData(format);
        if h.is_null() { return None }
        let p = GlobalLock(h) as *const u8;
        if p.is_null() { return None }
        let b = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        GlobalUnlock(h);
        Some(b)
    }
}
/// The copied part of a web page, or None when the clipboard has no HTML.
pub fn read_html(nap: u64) -> Option<String> { fragment(&read(html_format(), nap)?) }
pub fn read_text() -> String {
    let b = read(CF_UNICODETEXT as u32, PATIENT).unwrap_or_default();
    String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect::<Vec<_>>())
}
pub fn set_text(text: &str) {
    let w = wide(text);
    let Some(_open) = Open::new(PATIENT) else { return };
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if h.is_null() { return }
        std::ptr::copy_nonoverlapping(w.as_ptr(), GlobalLock(h) as *mut u16, w.len());
        GlobalUnlock(h);
        EmptyClipboard();
        SetClipboardData(CF_UNICODETEXT as u32, h);
    }
}

/// What a hotkey reads. `before` is the text that the copy replaced.
#[derive(Default)]
pub struct Grab { pub text: String, pub html: String, pub before: Option<String> }

fn press(keys: &[(u16, bool)]) {
    let list: Vec<INPUT> = keys.iter().map(|(vk, up)| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *vk, wScan: 0, dwFlags: if *up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } } }).collect();
    unsafe { SendInput(list.len() as u32, list.as_ptr(), size_of::<INPUT>() as i32) };
}

/// Copy the marked text of the program in front. Nothing marked: the text that is on the clipboard already. Call it on a background thread.
pub fn grab() -> Grab {
    let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
    // The user still holds Ctrl+Alt. With these keys down, Ctrl+C is another key.
    let held = || [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN].into_iter().filter(|k| unsafe { GetAsyncKeyState(*k as i32) } < 0).collect::<Vec<_>>();
    let end = Instant::now() + Duration::from_millis(1500);
    while !held().is_empty() && Instant::now() < end { nap(20) }
    let still: Vec<_> = held().into_iter().map(|k| (k, true)).collect();
    if !still.is_empty() { press(&still) }
    nap(50);
    let (seq, before) = (unsafe { GetClipboardSequenceNumber() }, read_text());
    press(&[(VK_CONTROL, false), (VK_C, false), (VK_C, true), (VK_CONTROL, true)]);
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        nap(30);
        if unsafe { GetClipboardSequenceNumber() } == seq { continue }
        let mut text = read_text();
        // Some programs empty the clipboard first and fill it a moment later.
        if text.trim().is_empty() { nap(50); text = read_text() }
        if text.trim().is_empty() { break }
        return Grab { text, html: read_html(PATIENT).unwrap_or_default(), before: Some(before) }
    }
    Grab { text: before, html: read_html(PATIENT).unwrap_or_default(), before: None }
}

/// Cut the fragment out. The header counts UTF-8 bytes.
pub fn fragment(b: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&b[..b.len().min(400)]).to_string();
    let num = |key: &str| head.split_once(key)?.1.trim_start().chars().take_while(char::is_ascii_digit).collect::<String>().parse::<usize>().ok();
    let pick = |a: &str, z: &str| { let (a, z) = (num(a)?, num(z)?); (a < z && z <= b.len()).then(|| &b[a..z]) };
    let part = pick("StartFragment:", "EndFragment:").or_else(|| pick("StartHTML:", "EndHTML:"))?;
    Some(String::from_utf8_lossy(part).trim_end_matches('\0').to_string())
}

#[cfg(test)]
mod tests {
    fn cf_html(html: &str) -> String {
        let (pre, post) = ("<html><body>\r\n<!--StartFragment-->", "<!--EndFragment-->\r\n</body></html>");
        let head = 105; // the size of the header below
        let (a, z) = (head + pre.len(), head + pre.len() + html.len());
        format!("Version:0.9\r\nStartHTML:{head:010}\r\nEndHTML:{:010}\r\nStartFragment:{a:010}\r\nEndFragment:{z:010}\r\n{pre}{html}{post}", z + post.len())
    }

    #[test]
    fn cuts_the_fragment_by_bytes() {
        let c = cf_html("<b>ľúbiť</b>");
        assert_eq!(super::fragment(c.as_bytes()).as_deref(), Some("<b>ľúbiť</b>"));
        assert_eq!(super::fragment(b"nothing"), None);
    }
}
