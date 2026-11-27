// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Synthetic input via SendInput. Keys are sent as scancodes so they land on
//! the same physical key regardless of the active keyboard layout.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, VIRTUAL_KEY,
};

/// HID keyboard usage -> (set-1 scancode, extended).
pub fn usage_to_scan(u: u8) -> Option<(u16, bool)> {
    const LETTERS: [u16; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16,
        0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    let r = match u {
        0x04..=0x1d => (LETTERS[(u - 0x04) as usize], false),
        0x1e..=0x27 => ((u - 0x1e + 0x02) as u16, false),
        0x28 => (0x1c, false),
        0x29 => (0x01, false),
        0x2a => (0x0e, false),
        0x2b => (0x0f, false),
        0x2c => (0x39, false),
        0x2d => (0x0c, false),
        0x2e => (0x0d, false),
        0x2f => (0x1a, false),
        0x30 => (0x1b, false),
        0x31 | 0x32 => (0x2b, false),
        0x33 => (0x27, false),
        0x34 => (0x28, false),
        0x35 => (0x29, false),
        0x36 => (0x33, false),
        0x37 => (0x34, false),
        0x38 => (0x35, false),
        0x39 => (0x3a, false),
        0x3a..=0x43 => ((u - 0x3a + 0x3b) as u16, false),
        0x44 => (0x57, false),
        0x45 => (0x58, false),
        0x46 => (0x37, true),
        0x47 => (0x46, false),
        0x48 => (0x45, false), // Pause: approximated, sent via VK below
        0x49 => (0x52, true),
        0x4a => (0x47, true),
        0x4b => (0x49, true),
        0x4c => (0x53, true),
        0x4d => (0x4f, true),
        0x4e => (0x51, true),
        0x4f => (0x4d, true),
        0x50 => (0x4b, true),
        0x51 => (0x50, true),
        0x52 => (0x48, true),
        0x53 => (0x45, false),
        0x54 => (0x35, true),
        0x55 => (0x37, false),
        0x56 => (0x4a, false),
        0x57 => (0x4e, false),
        0x58 => (0x1c, true),
        0x59 => (0x4f, false),
        0x5a => (0x50, false),
        0x5b => (0x51, false),
        0x5c => (0x4b, false),
        0x5d => (0x4c, false),
        0x5e => (0x4d, false),
        0x5f => (0x47, false),
        0x60 => (0x48, false),
        0x61 => (0x49, false),
        0x62 => (0x52, false),
        0x63 => (0x53, false),
        0x64 => (0x56, false),
        0x65 => (0x5d, true),
        0x68..=0x72 => ((u - 0x68 + 0x64) as u16, false),
        0x73 => (0x76, false),
        0xe0 => (0x1d, false),
        0xe1 => (0x2a, false),
        0xe2 => (0x38, false),
        0xe3 => (0x5b, true),
        0xe4 => (0x1d, true),
        0xe5 => (0x36, false),
        0xe6 => (0x38, true),
        0xe7 => (0x5c, true),
        _ => return None,
    };
    Some(r)
}

/// Reverse of `usage_to_scan`, for recording.
pub fn scan_to_usage(scan: u16, extended: bool) -> Option<u8> {
    (0x04u8..=0xe7).find(|u| usage_to_scan(*u) == Some((scan, extended)))
}

fn key_input(scan: u16, extended: bool, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_SCANCODE;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: 0, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MKULTRA_TAG } },
    }
}

fn vk_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: MKULTRA_TAG },
        },
    }
}

/// Marks our own injected events so the recorder can ignore them.
pub const MKULTRA_TAG: usize = 0x4d4b_554c;

fn send(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

fn modifier_usages(modifiers: u8) -> Vec<u8> {
    (0..8).filter(|b| modifiers & (1 << b) != 0).map(|b| 0xe0 + b).collect()
}

fn usage_inputs(u: u8, up: bool) -> Option<INPUT> {
    if u == 0x48 {
        return Some(vk_input(0x13, up)); // VK_PAUSE
    }
    usage_to_scan(u).map(|(s, e)| key_input(s, e, up))
}

pub fn chord_down(modifiers: u8, key: u8) {
    let mut v: Vec<INPUT> = modifier_usages(modifiers).into_iter().filter_map(|m| usage_inputs(m, false)).collect();
    if key != 0 {
        v.extend(usage_inputs(key, false));
    }
    send(&v);
}

pub fn chord_up(modifiers: u8, key: u8) {
    let mut v = Vec::new();
    if key != 0 {
        v.extend(usage_inputs(key, true));
    }
    v.extend(modifier_usages(modifiers).into_iter().rev().filter_map(|m| usage_inputs(m, true)));
    send(&v);
}

pub fn chord_tap(modifiers: u8, key: u8) {
    chord_down(modifiers, key);
    std::thread::sleep(std::time::Duration::from_millis(12));
    chord_up(modifiers, key);
}

pub fn text(s: &str) {
    let mut v = Vec::new();
    for unit in s.encode_utf16() {
        for up in [false, true] {
            v.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0,
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                        time: 0,
                        dwExtraInfo: MKULTRA_TAG,
                    },
                },
            });
        }
    }
    send(&v);
}

pub fn consumer_vk(usage: u16) -> Option<VIRTUAL_KEY> {
    Some(match usage {
        0x00cd => 0xb3,
        0x00b5 => 0xb0,
        0x00b6 => 0xb1,
        0x00b7 => 0xb2,
        0x00e2 => 0xad,
        0x00e9 => 0xaf,
        0x00ea => 0xae,
        0x0192 => 0xb7,
        0x0194 => 0xb6,
        0x0223 => 0xac,
        0x0224 => 0xa6,
        0x0225 => 0xa7,
        _ => return None,
    })
}

pub fn media(usage: u16, up: bool) {
    if let Some(vk) = consumer_vk(usage) {
        send(&[vk_input(vk, up)]);
    }
}

pub fn mouse_buttons(mask: u16, up: bool) {
    let mut v = Vec::new();
    let mut push = |flags, data| {
        v.push(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: MKULTRA_TAG } },
        })
    };
    if mask & 1 != 0 {
        push(if up { MOUSEEVENTF_LEFTUP } else { MOUSEEVENTF_LEFTDOWN }, 0);
    }
    if mask & 2 != 0 {
        push(if up { MOUSEEVENTF_RIGHTUP } else { MOUSEEVENTF_RIGHTDOWN }, 0);
    }
    if mask & 4 != 0 {
        push(if up { MOUSEEVENTF_MIDDLEUP } else { MOUSEEVENTF_MIDDLEDOWN }, 0);
    }
    if mask & 8 != 0 {
        push(if up { MOUSEEVENTF_XUP } else { MOUSEEVENTF_XDOWN }, 1);
    }
    if mask & 16 != 0 {
        push(if up { MOUSEEVENTF_XUP } else { MOUSEEVENTF_XDOWN }, 2);
    }
    send(&v);
}

pub fn launch(target: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", target]).creation_flags(0x0800_0000).spawn();
}

/// Run a macro's steps in order on the calling thread.
pub fn run_steps(steps: &[mk_core::macros::Step]) {
    use mk_core::macros::Step;
    for step in steps {
        match step {
            Step::Tap { modifiers, key } => chord_tap(*modifiers, *key),
            Step::Down { modifiers, key } => chord_down(*modifiers, *key),
            Step::Up { modifiers, key } => chord_up(*modifiers, *key),
            Step::Text { text: t } => text(t),
            Step::Media { usage } => {
                media(*usage, false);
                media(*usage, true);
            }
            Step::Delay { ms } => std::thread::sleep(std::time::Duration::from_millis((*ms).min(60_000) as u64)),
            Step::Launch { target } => launch(target),
        }
    }
}
