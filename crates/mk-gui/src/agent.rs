// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! User-session agent (`mkultra.exe --agent`): runs G-key macros.
//!
//! Macros need the signed-in user's desktop to inject input, so they can't
//! live in the LocalSystem service. While it runs, the agent puts the keyboard's G/M/MR keys in software mode (0x8010) and then:
//!  * G-key with a macro  -> runs the macro;
//!  * G-key without one   -> emulates that key's onboard binding (so nothing
//!                           stops working);
//!  * M1-M3               -> switches the macro bank and its LED;
//!  * MR                  -> records a macro: MR, then the target G-key, type,
//!                           MR again to save.
//! On exit software mode is switched off and the keyboard runs from its
//! onboard profile again.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use mk_core::config::{config_path, Config};
use mk_core::discovery;
use mk_core::hidpp::{feature, DeviceKind, LogiDevice};
use mk_core::macros::{macro_key, Macro, Step};
use mk_core::onboard::{Binding, OnboardSnapshot};
use mk_core::transport::swid;
use mk_core::HidApi;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, SetEvent, WaitForSingleObject};
const SYNCHRONIZE: u32 = 0x0010_0000;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::input;

const MUTEX_NAME: &str = "Local\\MKUltraAgent";
const STOP_EVENT: &str = "Local\\MKUltraAgentStop";
const EVENT_MODIFY_STATE: u32 = 0x0002;

/// Ask a running agent to put the keyboard back in onboard mode and exit.
pub fn request_stop() -> bool {
    let name = wide(STOP_EVENT);
    let h = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
    if h.is_null() {
        return false;
    }
    unsafe {
        SetEvent(h);
        windows_sys::Win32::Foundation::CloseHandle(h);
    }
    true
}
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "MKUltraAgent";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_running() -> bool {
    let name = wide(MUTEX_NAME);
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    if h.is_null() {
        false
    } else {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
        true
    }
}

pub fn spawn_detached() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe).arg("--agent").creation_flags(DETACHED_PROCESS).spawn().map(|_| ())
}

pub fn autostart_enabled() -> bool {
    std::process::Command::new("reg")
        .args(["query", RUN_KEY, "/v", RUN_VALUE])
        .creation_flags_hidden()
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn set_autostart(on: bool) -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    set_autostart_for(on, &exe)
}

/// Same as [`set_autostart`], for a given executable (the installed copy).
pub fn set_autostart_for(on: bool, exe: &std::path::Path) -> bool {
    let mut cmd = std::process::Command::new("reg");
    if on {
        let exe = exe.display().to_string();
        cmd.args(["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &format!("\"{exe}\" --agent"), "/f"]);
    } else {
        cmd.args(["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
    }
    cmd.creation_flags_hidden().status().map(|s| s.success()).unwrap_or(false)
}

trait Hidden {
    fn creation_flags_hidden(&mut self) -> &mut Self;
}
impl Hidden for std::process::Command {
    fn creation_flags_hidden(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

fn log(line: &str) {
    let dir = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_default().join("MKUltra");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("agent.log")) {
        let t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{t} {line}");
    }
}

// ------------------------------------------------------------------ recorder

struct Recording {
    steps: Vec<Step>,
    last: Instant,
}

static RECORDING: OnceLock<Mutex<Option<Recording>>> = OnceLock::new();

fn recording() -> &'static Mutex<Option<Recording>> {
    RECORDING.get_or_init(|| Mutex::new(None))
}

unsafe extern "system" fn ll_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lparam as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != input::MKULTRA_TAG {
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(wparam as u32, WM_KEYUP | WM_SYSKEYUP);
            if down || up {
                if let Some(rec) = recording().lock().unwrap().as_mut() {
                    if let Some(u) = input::scan_to_usage(k.scanCode as u16, k.flags & LLKHF_EXTENDED != 0) {
                        let gap = rec.last.elapsed().as_millis() as u32;
                        if !rec.steps.is_empty() && gap >= 10 {
                            rec.steps.push(Step::Delay { ms: gap });
                        }
                        rec.last = Instant::now();
                        let (modifiers, key) = if (0xe0..=0xe7).contains(&u) { (1u8 << (u - 0xe0), 0u8) } else { (0, u) };
                        // Ignore autorepeat: a Down for a key already down.
                        let repeat = down && rec.steps.iter().rev().find_map(|s| match s {
                            Step::Down { modifiers: m, key: kk } if *m == modifiers && *kk == key => Some(true),
                            Step::Up { modifiers: m, key: kk } if *m == modifiers && *kk == key => Some(false),
                            _ => None,
                        }) == Some(true);
                        if !repeat {
                            rec.steps.push(if down { Step::Down { modifiers, key } } else { Step::Up { modifiers, key } });
                        } else if matches!(rec.steps.last(), Some(Step::Delay { .. })) {
                            rec.steps.pop();
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

/// Collapse Down k / [Delay < 150] / Up k into Tap k for readability.
fn tidy(steps: Vec<Step>) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    let mut i = 0;
    while i < steps.len() {
        if let Step::Down { modifiers, key } = steps[i] {
            let (j, short) = match steps.get(i + 1) {
                Some(Step::Delay { ms }) if *ms < 150 => (i + 2, true),
                _ => (i + 1, true),
            };
            if short {
                if let Some(Step::Up { modifiers: m2, key: k2 }) = steps.get(j) {
                    if *m2 == modifiers && *k2 == key {
                        out.push(Step::Tap { modifiers, key });
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        out.push(steps[i].clone());
        i += 1;
    }
    out
}

// --------------------------------------------------------------------- agent

struct Kb {
    dev: LogiDevice,
    software: bool,
    onboard: Option<OnboardSnapshot>,
    bank: u16,
    gmask: u16,
    mmask: u16,
    mr: bool,
}

pub fn run() {
    let name = wide(MUTEX_NAME);
    let _mutex: HANDLE = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return; // another agent is already running in this session
    }
    log("agent started");
    let stop_name = wide(STOP_EVENT);
    let stop_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, stop_name.as_ptr()) };

    // Hook thread with its own message loop (needed by WH_KEYBOARD_LL).
    std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_hook), std::ptr::null_mut(), 0);
        if hook.is_null() {
            log("keyboard hook failed; MR recording disabled");
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
    });

    let stop = Arc::new(AtomicBool::new(false));
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            log(&format!("hidapi: {e}"));
            return;
        }
    };
    let mut config = Config::load();
    let mut stamp = cfg_stamp();
    let mut kb: Option<Kb> = None;
    let mut last_scan = Instant::now() - Duration::from_secs(10);
    let mut armed = false; // MR pressed, waiting for the target G-key
    let mut target: Option<String> = None;
    let mut held: HashMap<u8, Binding> = HashMap::new();

    while !stop.load(Ordering::SeqCst) {
        if !stop_event.is_null() && unsafe { WaitForSingleObject(stop_event, 0) } == 0 {
            log("stop requested");
            break;
        }
        if cfg_stamp() != stamp {
            stamp = cfg_stamp();
            config = Config::load();
            log("config reloaded");
        }
        if kb.as_ref().is_none_or(|k| !k.dev.transport.is_alive()) && last_scan.elapsed() > Duration::from_secs(3) {
            last_scan = Instant::now();
            let _ = api.refresh_devices();
            kb = discovery::discover(&api, swid::AGENT).into_iter().find(|d| d.kind == DeviceKind::Keyboard && d.has(feature::GKEYS)).map(|dev| {
                let onboard = dev.read_onboard().ok();
                let bank = onboard.as_ref().map(|o| o.current).filter(|c| (1..=3).contains(c)).unwrap_or(1);
                log(&format!("keyboard: {} bank M{bank}", dev.name));
                Kb { dev, software: false, onboard, bank, gmask: 0, mmask: 0, mr: false }
            });
        }
        let Some(k) = kb.as_mut() else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let macros = config.devices.get(&k.dev.key()).map(|c| c.macros.clone()).unwrap_or_default();
        let want_software = true;
        if want_software != k.software {
            match k.dev.set_gkey_software(want_software) {
                Ok(()) => {
                    k.software = want_software;
                    log(&format!("G-key software mode {}", if want_software { "ON" } else { "OFF" }));
                    if want_software {
                        let _ = k.dev.feature_call(feature::MKEYS, 1, &[1 << (k.bank - 1)]);
                    }
                }
                Err(e) => {
                    log(&format!("software mode: {e}"));
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            }
        }
        let Some(n) = k.dev.transport.wait_notification(Duration::from_millis(250)) else { continue };
        if !k.software {
            continue;
        }

        // ---- G-keys
        if let Some(mask) = k.dev.gkey_mask(&n) {
            let pressed = mask & !k.gmask;
            let released = k.gmask & !mask;
            k.gmask = mask;
            for g in 0..16u8 {
                let bit = 1u16 << g;
                let gkey = g + 1;
                if pressed & bit != 0 {
                    if armed {
                        armed = false;
                        target = Some(macro_key(k.bank, gkey));
                        *recording().lock().unwrap() = Some(Recording { steps: Vec::new(), last: Instant::now() });
                        log(&format!("recording into {}", macro_key(k.bank, gkey)));
                        continue;
                    }
                    if let Some(m) = macros.get(&macro_key(k.bank, gkey)) {
                        let steps = m.steps.clone();
                        std::thread::spawn(move || input::run_steps(&steps));
                    } else if let Some(b) = onboard_binding(k, gkey) {
                        if let Binding::Profile(n) = b {
                            if (1..=3).contains(&n) {
                                k.bank = n as u16;
                                let _ = k.dev.feature_call(feature::MKEYS, 1, &[1 << (n - 1)]);
                            }
                            continue;
                        }
                        press(&b);
                        held.insert(gkey, b);
                    }
                }
                if released & bit != 0 {
                    if let Some(b) = held.remove(&gkey) {
                        release(&b);
                    }
                }
            }
            continue;
        }
        // ---- M-keys / MR
        let idx_m = k.dev.feature_index(feature::MKEYS);
        let idx_mr = k.dev.feature_index(feature::MR);
        if n.len() >= 5 && n[1] == k.dev.index && n[3] & 0x0f == 0 {
            if Some(n[2]) == idx_m {
                let mask = n[4] as u16;
                let pressed = mask & !k.mmask;
                k.mmask = mask;
                for b in 0..3u16 {
                    if pressed & (1 << b) != 0 {
                        k.bank = b + 1;
                        let _ = k.dev.feature_call(feature::MKEYS, 1, &[1 << b]);
                        log(&format!("bank M{}", k.bank));
                    }
                }
            } else if Some(n[2]) == idx_mr {
                let down = n[4] & 1 != 0;
                if down && !k.mr {
                    let finished = recording().lock().unwrap().take();
                    if let (Some(rec), Some(key)) = (finished, target.take()) {
                        let steps = tidy(rec.steps);
                        log(&format!("recorded {} steps into {key}", steps.len()));
                        let mut cfg = Config::load();
                        let dc = cfg.devices.entry(k.dev.key()).or_insert_with(|| {
                            // Only macros: nothing for the service to enforce.
                            let mut c = mk_core::config::DeviceConfig::new(k.dev.name.clone());
                            c.enforce = false;
                            c
                        });
                        dc.macros.insert(key.clone(), Macro { name: format!("Grabada {key}"), steps });
                        if let Err(e) = cfg.save() {
                            log(&format!("save failed: {e}"));
                        }
                        armed = false;
                        let _ = k.dev.feature_call(feature::MR, 0, &[0]);
                    } else if armed {
                        armed = false;
                        let _ = k.dev.feature_call(feature::MR, 0, &[0]);
                    } else {
                        armed = true;
                        let _ = k.dev.feature_call(feature::MR, 0, &[1]);
                        log("MR armed: press the target G-key");
                    }
                }
                k.mr = down;
            }
        }
    }
    if let Some(k) = kb {
        let _ = k.dev.set_gkey_software(false);
        let _ = k.dev.feature_call(feature::MR, 0, &[0]);
        log("G-keys back to onboard mode");
    }
}

fn onboard_binding(k: &Kb, gkey: u8) -> Option<Binding> {
    let snap = k.onboard.as_ref()?;
    let p = snap.profiles.iter().find(|p| p.sector == k.bank)?;
    p.buttons.get(gkey as usize - 1).copied()
}

fn press(b: &Binding) {
    match *b {
        Binding::Key { modifiers, key } => input::chord_down(modifiers, key),
        Binding::Consumer(u) => input::media(u, false),
        Binding::Mouse(m) => input::mouse_buttons(m, false),
        _ => {}
    }
}

fn release(b: &Binding) {
    match *b {
        Binding::Key { modifiers, key } => input::chord_up(modifiers, key),
        Binding::Consumer(u) => input::media(u, true),
        Binding::Mouse(m) => input::mouse_buttons(m, true),
        _ => {}
    }
}

fn cfg_stamp() -> Option<SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_collapses_quick_taps_and_keeps_holds() {
        let steps = vec![
            Step::Down { modifiers: 0, key: 0x04 },
            Step::Delay { ms: 40 },
            Step::Up { modifiers: 0, key: 0x04 },
            Step::Delay { ms: 300 },
            Step::Down { modifiers: 0, key: 0x05 },
            Step::Delay { ms: 800 },
            Step::Up { modifiers: 0, key: 0x05 },
        ];
        let out = tidy(steps);
        assert_eq!(out[0], Step::Tap { modifiers: 0, key: 0x04 });
        assert_eq!(out[1], Step::Delay { ms: 300 });
        assert_eq!(out[2], Step::Down { modifiers: 0, key: 0x05 });
        assert_eq!(out.len(), 5);
    }

    #[test]
    fn every_picker_key_has_a_scancode_that_maps_back() {
        for (u, label) in mk_core::keys::KEYS {
            let (scan, ext) = crate::input::usage_to_scan(*u).unwrap_or_else(|| panic!("no scancode for {label}"));
            let back = crate::input::scan_to_usage(scan, ext).unwrap();
            assert_eq!(crate::input::usage_to_scan(back), Some((scan, ext)), "{label}");
        }
    }
}
