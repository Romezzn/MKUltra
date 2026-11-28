// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Native window glue: the borderless window's Win11 styling, hiding to and
//! restoring from the notification area (tray), single instance, and the
//! app icon (drawn in code, no assets).

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmExtendFrameIntoClientArea, DwmSetWindowAttribute};
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The main window (set once it exists).
static MAIN: AtomicIsize = AtomicIsize::new(0);
/// Whether the main window is on screen (not hidden in the tray nor minimized).
/// The device worker skips its status polling while this is false.
pub static VISIBLE: AtomicBool = AtomicBool::new(true);
/// Set while a flash write is running, so "Salir" waits for it.
pub static BUSY: AtomicBool = AtomicBool::new(false);
/// "Minimize to tray": a window minimized by Windows (Win+↓, taskbar) is
/// moved to the tray. Watched by the tray thread, because a minimized window
/// gets no frames.
pub static MINIMIZE_TO_TRAY: AtomicBool = AtomicBool::new(false);

const INSTANCE_MUTEX: &str = "Local\\MKUltraGui";
const SHOW_EVENT: &str = "Local\\MKUltraGuiShow";
pub const QUIT_EVENT: &str = "Local\\MKUltraGuiQuit";
const EVENT_MODIFY_STATE: u32 = 0x0002;
const WM_TRAY: u32 = WM_APP + 1;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn hwnd() -> Option<HWND> {
    let h = MAIN.load(Ordering::SeqCst);
    (h != 0).then_some(h as HWND)
}

/// Remember the main window and give it the Windows 11 look a borderless
/// window loses: rounded corners, drop shadow and a tinted 1 px border.
pub fn attach(handle: isize) {
    MAIN.store(handle, Ordering::SeqCst);
    let h = handle as HWND;
    unsafe {
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWA_BORDER_COLOR: u32 = 34;
        const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
        let round: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const i32 as _, 4);
        let border: u32 = 0x0060_4A12; // COLORREF 0x00BBGGRR: dim cyan
        DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &border as *const u32 as _, 4);
        let dark: i32 = 1;
        DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const i32 as _, 4);
        let m = MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 };
        DwmExtendFrameIntoClientArea(h, &m);
    }
}

/// Hide the window into the tray (no taskbar button).
pub fn hide() {
    if let Some(h) = hwnd() {
        unsafe { ShowWindow(h, SW_HIDE) };
    }
    VISIBLE.store(false, Ordering::SeqCst);
}

/// Bring the window back from the tray (or from minimized) and focus it.
pub fn show(ctx: &egui::Context) {
    if let Some(h) = hwnd() {
        unsafe {
            ShowWindowAsync(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h);
        }
    }
    VISIBLE.store(true, Ordering::SeqCst);
    ctx.request_repaint();
}

// ------------------------------------------------------------ single instance

/// Holds the single-instance mutex for the life of the GUI.
pub struct Instance(HANDLE);

impl Instance {
    /// Release the mutex early (before handing over to a freshly installed copy).
    pub fn release(self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// Claim the GUI's single instance. If another one is already running it is
/// asked to show its window and `None` is returned.
pub fn claim_instance() -> Option<Instance> {
    let name = wide(INSTANCE_MUTEX);
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            windows_sys::Win32::Foundation::CloseHandle(h);
        }
        signal(SHOW_EVENT);
        return None;
    }
    Some(Instance(h))
}

/// Whether a GUI instance (this one or another) holds the single-instance mutex.
pub fn gui_running() -> bool {
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let name = wide(INSTANCE_MUTEX);
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
    if h.is_null() {
        return false;
    }
    unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
    true
}

/// Set a named event of a running GUI; false if none is running.
pub fn signal(event: &str) -> bool {
    let name = wide(event);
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

// ------------------------------------------------------------------- tray

static TRAY_CTX: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

/// Start the notification-area icon on its own thread. It stays for the life
/// of the process: click to show the window, right click for the menu.
pub fn start_tray(ctx: egui::Context) {
    let _ = TRAY_CTX.set(ctx);
    std::thread::Builder::new()
        .name("tray".into())
        .spawn(|| unsafe { tray_thread() })
        .expect("tray thread");
}

unsafe fn notify_data(wnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = wnd;
    nid.uID = 1;
    nid
}

unsafe fn add_icon(wnd: HWND) {
    let mut nid = notify_data(wnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    let size = GetSystemMetrics(SM_CXSMICON).max(16);
    let png = icon_png(size as u32 * 2);
    nid.hIcon = CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, size, size, 0);
    for (i, c) in "MK//ULTRA".encode_utf16().enumerate() {
        nid.szTip[i] = c;
    }
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn tray_thread() {
    let class = wide("MKUltraTray");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(tray_proc),
        hInstance: std::ptr::null_mut(),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassW(&wc);
    // A hidden top-level window (not message-only) so it also hears
    // "TaskbarCreated" when Explorer restarts.
    let wnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
    add_icon(wnd);

    let show_name = wide(SHOW_EVENT);
    let quit_name = wide(QUIT_EVENT);
    let events = [CreateEventW(std::ptr::null(), 0, 0, show_name.as_ptr()), CreateEventW(std::ptr::null(), 0, 0, quit_name.as_ptr())];
    loop {
        let r = MsgWaitForMultipleObjects(2, events.as_ptr(), 0, 250, QS_ALLINPUT);
        if MINIMIZE_TO_TRAY.load(Ordering::SeqCst) {
            if let Some(h) = hwnd() {
                if IsIconic(h) != 0 && IsWindowVisible(h) != 0 {
                    hide();
                }
            }
        }
        if r == 0 {
            if let Some(ctx) = TRAY_CTX.get() {
                show(ctx);
            }
        } else if r == 1 {
            quit(wnd);
        }
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Exit the whole app: drop the tray icon and wait out any flash write.
fn quit(wnd: HWND) -> ! {
    unsafe {
        let nid = notify_data(wnd);
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
    for _ in 0..300 {
        if !BUSY.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::process::exit(0);
}

/// Remove the icon on a normal exit too (otherwise it lingers until hovered).
pub fn remove_tray() {
    let class = wide("MKUltraTray");
    unsafe {
        let wnd = FindWindowW(class.as_ptr(), class.as_ptr());
        if !wnd.is_null() {
            let nid = notify_data(wnd);
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}

unsafe extern "system" fn tray_proc(wnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    static TASKBAR_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let taskbar_created = *TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    if msg == taskbar_created {
        add_icon(wnd);
        return 0;
    }
    if msg == WM_TRAY {
        match (lparam & 0xFFFF) as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                if let Some(ctx) = TRAY_CTX.get() {
                    show(ctx);
                }
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, wide("Abrir MK//ULTRA").as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(menu, MF_STRING, 2, wide("Salir").as_ptr());
                SetMenuDefaultItem(menu, 1, 0);
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetForegroundWindow(wnd);
                let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, wnd, std::ptr::null());
                PostMessageW(wnd, WM_NULL, 0, 0);
                DestroyMenu(menu);
                match cmd {
                    1 => {
                        if let Some(ctx) = TRAY_CTX.get() {
                            show(ctx);
                        }
                    }
                    2 => quit(wnd),
                    _ => {}
                }
            }
            _ => {}
        }
        return 0;
    }
    DefWindowProcW(wnd, msg, wparam, lparam)
}

// ------------------------------------------------------------------- icon

/// The app emblem as straight (non-premultiplied) RGBA: a dark chamfered tile
/// with a cyan outline, a cyan "M" stroke and a magenta "//".
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let seg = |px: f32, py: f32, (ax, ay): (f32, f32), (bx, by): (f32, f32)| {
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        ((px - ax - t * dx).powi(2) + (py - ay - t * dy).powi(2)).sqrt()
    };
    let m = s * 0.04;
    let cut = s * 0.22;
    // Signed distance (negative inside) to the chamfered tile.
    let tile = |x: f32, y: f32| {
        let d_box = (m - x).max(x - (s - m)).max(m - y).max(y - (s - m));
        let d_tl = ((m + cut) - (x + y)) / std::f32::consts::SQRT_2;
        let d_br = ((x + y) - (2.0 * s - 2.0 * m - cut)) / std::f32::consts::SQRT_2;
        d_box.max(d_tl).max(d_br)
    };
    let p = |fx: f32, fy: f32| (fx * s, fy * s);
    let m_stroke = [p(0.22, 0.72), p(0.22, 0.30), p(0.40, 0.52), p(0.58, 0.30), p(0.58, 0.72)];
    let slashes = [(p(0.66, 0.74), p(0.76, 0.28)), (p(0.76, 0.74), p(0.86, 0.28))];
    let w_line = (s * 0.075).max(1.2);
    let w_border = (s * 0.045).max(1.0);
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = tile(fx, fy);
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let mut c = [8.0f32, 12.0, 26.0];
            let blend = |c: &mut [f32; 3], col: [f32; 3], a: f32| {
                for i in 0..3 {
                    c[i] = c[i] * (1.0 - a) + col[i] * a;
                }
            };
            // Outline: the band within `w_border` of the tile's edge.
            let edge = (w_border + d + 0.5).clamp(0.0, 1.0);
            blend(&mut c, [0.0, 229.0, 255.0], edge * 0.9);
            let dm = m_stroke.windows(2).map(|w| seg(fx, fy, w[0], w[1])).fold(f32::MAX, f32::min);
            blend(&mut c, [0.0, 229.0, 255.0], (w_line - dm + 0.5).clamp(0.0, 1.0));
            let ds = slashes.iter().map(|&(a, b)| seg(fx, fy, a, b)).fold(f32::MAX, f32::min);
            blend(&mut c, [255.0, 43.0, 214.0], (w_line - ds + 0.5).clamp(0.0, 1.0));
            let i = ((y * size + x) * 4) as usize;
            out[i] = c[0] as u8;
            out[i + 1] = c[1] as u8;
            out[i + 2] = c[2] as u8;
            out[i + 3] = (cover * 255.0) as u8;
        }
    }
    out
}

pub fn icon_png(size: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_raw(size, size, icon_rgba(size)).expect("icon buffer");
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).expect("png encode");
    png
}

/// A .ico file (PNG-compressed entries) for shortcuts and "Apps".
pub fn icon_ico() -> Vec<u8> {
    let sizes = [16u32, 32, 48, 256];
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&s| icon_png(s)).collect();
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, png) in sizes.iter().zip(&pngs) {
        let dim = if *s >= 256 { 0 } else { *s as u8 };
        ico.extend_from_slice(&[dim, dim, 0, 0, 1, 0, 32, 0]);
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in pngs {
        ico.extend(png);
    }
    ico
}

pub fn icon_data(size: u32) -> egui::IconData {
    egui::IconData { rgba: icon_rgba(size), width: size, height: size }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ico_has_four_decodable_png_entries() {
        let ico = super::icon_ico();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 4, 0]);
        for i in 0..4 {
            let e = &ico[6 + 16 * i..6 + 16 * (i + 1)];
            let len = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
            let off = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
            let img = image::load_from_memory(&ico[off..off + len]).expect("png entry");
            let want = if e[0] == 0 { 256 } else { e[0] as u32 };
            assert_eq!(img.width(), want);
        }
    }
}
