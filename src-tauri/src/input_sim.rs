use crate::config::OutputMethod;
use anyhow::{anyhow, Result};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::copy_nonoverlapping;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Win32::Foundation::{HGLOBAL, HWND};
#[cfg(windows)]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
#[cfg(windows)]
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MAPVK_VK_TO_VSC, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_CONTROL, VK_DELETE,
    VK_DOWN, VK_END, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN,
    VK_SHIFT, VK_UP,
};

pub const SYNTHETIC_EXTRA_INFO: usize = 0x564F4943; // 'VOIC'
const CF_UNICODETEXT_ID: u32 = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseBtn {
    Left,
    Right,
    Middle,
}

#[cfg(windows)]
fn is_extended_vk(vk: u16) -> bool {
    matches!(
        VIRTUAL_KEY(vk),
        VK_UP
            | VK_DOWN
            | VK_LEFT
            | VK_RIGHT
            | VK_INSERT
            | VK_DELETE
            | VK_HOME
            | VK_END
            | VK_PRIOR
            | VK_NEXT
            | VK_LWIN
            | VK_RWIN
            | VK_RCONTROL
            | VK_RMENU
    )
}

#[cfg(windows)]
fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: SYNTHETIC_EXTRA_INFO,
            },
        },
    }
}

#[cfg(windows)]
fn mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: SYNTHETIC_EXTRA_INFO,
            },
        },
    }
}

#[cfg(windows)]
fn dispatch_inputs(inputs: &[INPUT]) -> bool {
    if inputs.is_empty() {
        return true;
    }
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}

pub fn move_mouse_relative(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    #[cfg(windows)]
    {
        let inp = mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE);
        dispatch_inputs(&[inp]);
    }
}

pub fn mouse_button(btn: MouseBtn, down: bool) {
    #[cfg(windows)]
    {
        let flag = match (btn, down) {
            (MouseBtn::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (MouseBtn::Left, false) => MOUSEEVENTF_LEFTUP,
            (MouseBtn::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (MouseBtn::Right, false) => MOUSEEVENTF_RIGHTUP,
            (MouseBtn::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (MouseBtn::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        };
        let inp = mouse_input(0, 0, 0, flag);
        dispatch_inputs(&[inp]);
    }
}

pub fn mouse_scroll(vertical_delta: i32, horizontal_delta: i32) {
    #[cfg(windows)]
    {
        let mut events = Vec::with_capacity(2);
        if vertical_delta != 0 {
            events.push(mouse_input(0, 0, vertical_delta as u32, MOUSEEVENTF_WHEEL));
        }
        if horizontal_delta != 0 {
            events.push(mouse_input(0, 0, horizontal_delta as u32, MOUSEEVENTF_HWHEEL));
        }
        dispatch_inputs(&events);
    }
}

pub fn send_vk(vk: u16, down: bool) {
    if vk == 0 {
        return;
    }
    #[cfg(windows)]
    {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if is_extended_vk(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        dispatch_inputs(&[key_input(vk, scan, flags)]);
    }
}

pub fn tap_vk(vk: u16) {
    send_vk(vk, true);
    send_vk(vk, false);
}

pub fn send_vk_chord(vks: &[u16]) {
    if vks.is_empty() {
        return;
    }
    #[cfg(windows)]
    {
        let mut events = Vec::with_capacity(vks.len() * 2);
        for &vk in vks {
            let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
            let flags = if is_extended_vk(vk) {
                KEYEVENTF_EXTENDEDKEY
            } else {
                KEYBD_EVENT_FLAGS(0)
            };
            events.push(key_input(vk, scan, flags));
        }
        for &vk in vks.iter().rev() {
            let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
            let mut flags = KEYEVENTF_KEYUP;
            if is_extended_vk(vk) {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            events.push(key_input(vk, scan, flags));
        }
        dispatch_inputs(&events);
    }
}

pub fn parse_kando_token(token: &str) -> Result<u16> {
    let t = token.trim();
    if t.is_empty() {
        return Err(anyhow!("empty key token"));
    }
    let lower = t.to_ascii_lowercase();
    if let Some(ch) = lower.strip_prefix("key") {
        if ch.len() == 1 {
            let b = ch.as_bytes()[0];
            if b.is_ascii_lowercase() {
                return Ok((b.to_ascii_uppercase()) as u16);
            }
        }
    }
    if let Some(d) = lower.strip_prefix("digit") {
        if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() {
            return Ok(d.as_bytes()[0] as u16);
        }
    }
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_lowercase() {
            return Ok((b.to_ascii_uppercase()) as u16);
        }
        if b.is_ascii_digit() {
            return Ok(b as u16);
        }
    }
    if let Some(fnum) = lower.strip_prefix('f') {
        if let Ok(n) = fnum.parse::<u16>() {
            if (1..=24).contains(&n) {
                return Ok(0x70 + (n - 1));
            }
        }
    }
    let vk = match lower.as_str() {
        "controlleft" | "ctrl" | "control" | "lctrl" => 0xA2,   // VK_LCONTROL
        "controlright" | "rctrl" => 0xA3,                        // VK_RCONTROL
        "shiftleft" | "shift" | "lshift" => 0xA0,                // VK_LSHIFT
        "shiftright" | "rshift" => 0xA1,                         // VK_RSHIFT
        "altleft" | "alt" | "lalt" => 0xA4,                      // VK_LMENU
        "altright" | "ralt" => 0xA5,                             // VK_RMENU
        "metaleft" | "meta" | "win" | "super" | "lwin" => 0x5B,  // VK_LWIN
        "metaright" | "rwin" => 0x5C,                            // VK_RWIN
        "arrowup" | "up" => 0x26,
        "arrowdown" | "down" => 0x28,
        "arrowleft" | "left" => 0x25,
        "arrowright" | "right" => 0x27,
        "enter" | "return" => 0x0D,
        "space" => 0x20,
        "backspace" => 0x08,
        "tab" => 0x09,
        "escape" | "esc" => 0x1B,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "period" | "." => 0xBE,
        "comma" | "," => 0xBC,
        "minus" | "-" => 0xBD,
        "equal" | "equals" | "=" => 0xBB,
        "slash" | "/" => 0xBF,
        "backslash" | "\\" => 0xDC,
        "semicolon" | ";" => 0xBA,
        "quote" | "'" => 0xDE,
        "bracketleft" | "[" => 0xDB,
        "bracketright" | "]" => 0xDD,
        "backquote" | "`" => 0xC0,
        "audiovolumeup" | "volumeup" => 0xAF,
        "audiovolumedown" | "volumedown" => 0xAE,
        "audiovolumemute" | "volumemute" => 0xAD,
        "mediatracknext" | "medianext" => 0xB0,
        "mediatrackprevious" | "mediaprev" => 0xB1,
        "mediaplaypause" => 0xB3,
        _ => return Err(anyhow!("unsupported key token: {token}")),
    };
    Ok(vk)
}

pub fn parse_kando_hotkey(spec: &str) -> Result<Vec<u16>> {
    let mut vks = Vec::new();
    for part in spec.split('+') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            vks.push(parse_kando_token(trimmed)?);
        }
    }
    if vks.is_empty() {
        return Err(anyhow!("empty hotkey specification"));
    }
    Ok(vks)
}

pub fn execute_kando_hotkey(spec: &str) -> Result<()> {
    let vks = parse_kando_hotkey(spec)?;
    send_vk_chord(&vks);
    Ok(())
}

#[cfg(windows)]
pub fn wait_modifiers_released(timeout_ms: u64) {
    let mods = [
        VK_LWIN.0,
        VK_RWIN.0,
        VK_SHIFT.0,
        VK_CONTROL.0,
        VK_MENU.0,
        VK_LSHIFT.0,
        VK_RSHIFT.0,
        VK_LCONTROL.0,
        VK_RCONTROL.0,
        VK_LMENU.0,
        VK_RMENU.0,
    ];
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        let any_down = mods
            .iter()
            .any(|&vk| unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 });
        if !any_down {
            break;
        }
        thread::sleep(Duration::from_millis(18));
    }
}

#[cfg(windows)]
pub fn set_clipboard_text(text: &str) -> bool {
    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let byte_len = utf16.len() * size_of::<u16>();

    let mut opened = false;
    for _ in 0..10 {
        if unsafe { OpenClipboard(HWND::default()).is_ok() } {
            opened = true;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    if !opened {
        return false;
    }

    let ok = unsafe {
        let _ = EmptyClipboard();
        match GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            Ok(hmem) => {
                let ptr = GlobalLock(hmem);
                if ptr.is_null() {
                    false
                } else {
                    copy_nonoverlapping(utf16.as_ptr() as *const u8, ptr as *mut u8, byte_len);
                    let _ = GlobalUnlock(hmem);
                    SetClipboardData(CF_UNICODETEXT_ID, windows::Win32::Foundation::HANDLE(hmem.0))
                        .is_ok()
                }
            }
            Err(_) => false,
        }
    };

    unsafe {
        let _ = CloseClipboard();
    }
    ok
}

#[cfg(windows)]
pub fn get_clipboard_text() -> Option<String> {
    let mut opened = false;
    for _ in 0..10 {
        if unsafe { OpenClipboard(HWND::default()).is_ok() } {
            opened = true;
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    if !opened {
        return None;
    }
    let res = unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT_ID).ok();
        if let Some(h) = handle {
            let gmem = HGLOBAL(h.0 as *mut c_void);
            let ptr = GlobalLock(gmem) as *const u16;
            if ptr.is_null() {
                None
            } else {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let s = String::from_utf16_lossy(slice);
                let _ = GlobalUnlock(gmem);
                Some(s)
            }
        } else {
            None
        }
    };
    unsafe {
        let _ = CloseClipboard();
    }
    res
}

#[cfg(windows)]
fn type_unicode_text(text: &str, delay_ms: u64) -> bool {
    wait_modifiers_released(600);
    let normalized = text.replace("\r\n", "\n");
    for ch in normalized.chars() {
        if ch == '\n' {
            tap_vk(VK_RETURN.0);
        } else {
            let mut buf = [0u16; 2];
            let units = ch.encode_utf16(&mut buf);
            let mut events = Vec::with_capacity(units.len() * 2);
            for &code_unit in units.iter() {
                events.push(key_input(0, code_unit, KEYEVENTF_UNICODE));
                events.push(key_input(0, code_unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
            if !dispatch_inputs(&events) {
                return false;
            }
        }
        if delay_ms > 0 {
            thread::sleep(Duration::from_millis(delay_ms));
        }
    }
    true
}

pub fn insert_transcript(
    text: &str,
    method: OutputMethod,
    type_delay_ms: u64,
    restore_clipboard: bool,
) -> bool {
    if text.is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        match method {
            OutputMethod::Type => type_unicode_text(text, type_delay_ms),
            OutputMethod::TypeAndClipboard => {
                let _ = set_clipboard_text(text);
                type_unicode_text(text, type_delay_ms)
            }
            OutputMethod::Clipboard => set_clipboard_text(text),
            OutputMethod::Paste | OutputMethod::TerminalPaste => {
                let prev = if restore_clipboard {
                    get_clipboard_text()
                } else {
                    None
                };
                if !set_clipboard_text(text) {
                    return false;
                }
                wait_modifiers_released(600);
                thread::sleep(Duration::from_millis(45));
                if method == OutputMethod::TerminalPaste {
                    send_vk_chord(&[VK_LCONTROL.0, VK_LSHIFT.0, b'V' as u16]);
                } else {
                    send_vk_chord(&[VK_LCONTROL.0, b'V' as u16]);
                }
                if let Some(old) = prev {
                    thread::sleep(Duration::from_millis(160));
                    let _ = set_clipboard_text(&old);
                }
                true
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (method, type_delay_ms, restore_clipboard);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_ESCAPE, VK_F1, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_OEM_COMMA,
        VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_SPACE, VK_TAB, VK_VOLUME_DOWN,
        VK_VOLUME_MUTE, VK_VOLUME_UP,
    };

    #[test]
    fn parses_kando_hotkeys() {
        assert_eq!(parse_kando_hotkey("AltLeft+F4").unwrap(), vec![0xA4, 0x73]);
        assert_eq!(
            parse_kando_hotkey("ControlLeft+ShiftLeft+KeyT").unwrap(),
            vec![0xA2, 0xA0, b'T' as u16]
        );
        assert_eq!(
            parse_kando_hotkey("MetaLeft+ArrowUp").unwrap(),
            vec![0x5B, 0x26]
        );
        assert_eq!(parse_kando_hotkey("AudioVolumeUp").unwrap(), vec![0xAF]);
    }

    #[test]
    fn suppresses_unused_warnings() {
        assert_eq!(VK_BACK.0, 0x08);
        assert_eq!(VK_ESCAPE.0, 0x1B);
        assert_eq!(VK_SPACE.0, 0x20);
        assert_eq!(VK_TAB.0, 0x09);
        assert_eq!(VK_OEM_COMMA.0, 0xBC);
        assert_eq!(VK_OEM_PERIOD.0, 0xBE);
        assert_eq!(VK_OEM_MINUS.0, 0xBD);
        assert_eq!(VK_OEM_PLUS.0, 0xBB);
        assert_eq!(VK_F1.0, 0x70);
        assert_eq!(VK_VOLUME_UP.0, 0xAF);
        assert_eq!(VK_VOLUME_DOWN.0, 0xAE);
        assert_eq!(VK_VOLUME_MUTE.0, 0xAD);
        assert_eq!(VK_MEDIA_NEXT_TRACK.0, 0xB0);
        assert_eq!(VK_MEDIA_PREV_TRACK.0, 0xB1);
    }
}
