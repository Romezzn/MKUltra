// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Installing a portable copy into `%ProgramFiles%\MKUltra`: files, icon,
//! Start menu entry, "Apps" (uninstall) entry and the boot service, plus the
//! matching uninstaller. The parts that need admin rights run in an elevated
//! copy of this same executable (`--install-elevated`, `--uninstall-elevated`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows_service::service::{ServiceAccess, ServiceState};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_YESNO, SW_HIDE};

use crate::service::SERVICE_NAME;
use crate::window::wide;

const UNINSTALL_KEY: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\MKUltra";
/// Plain name, so searching "mkultra" in the Start menu finds it.
const SHORTCUT: &str = "MKUltra.lnk";
/// Names used by earlier versions, removed on install/uninstall.
const OLD_SHORTCUTS: [&str; 1] = ["MK ULTRA.lnk"];
const NO_WINDOW: u32 = 0x0800_0000;

pub fn install_dir() -> PathBuf {
    let base = std::env::var("ProgramW6432").or_else(|_| std::env::var("ProgramFiles")).unwrap_or_else(|_| r"C:\Program Files".into());
    PathBuf::from(base).join("MKUltra")
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// True when this process is the installed copy.
pub fn running_installed() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| same_dir(d, &install_dir()))).unwrap_or(false)
}

/// The installed executable, if MKUltra is installed.
pub fn installed_exe() -> Option<PathBuf> {
    let exe = install_dir().join("mkultra.exe");
    exe.exists().then_some(exe)
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub service: bool,
    pub autostart: bool,
    pub start_hidden: bool,
    pub desktop: bool,
}

// ----------------------------------------------------------------- helpers

/// Run `exe args` with admin rights (UAC prompt) and wait for its exit code.
pub fn run_as_admin(exe: &Path, args: &str) -> Result<u32, String> {
    let verb = wide("runas");
    let file = wide(&exe.display().to_string());
    let params = wide(args);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err("Windows no concedió permisos de administrador (aviso cancelado)".into());
        }
        let mut code = 1u32;
        if WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0 {
            GetExitCodeProcess(info.hProcess, &mut code);
        }
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(NO_WINDOW)
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Create a .lnk with PowerShell's WScript.Shell. `folder` is a PowerShell
/// expression for the destination folder.
fn create_shortcut(folder_expr: &str, target: &Path, icon: &Path) -> Result<(), String> {
    let dir = target.parent().unwrap_or(Path::new("."));
    let script = format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ({folder_expr}) {lnk})); \
         $s.TargetPath = {t}; $s.WorkingDirectory = {d}; $s.IconLocation = {i}; \
         $s.Description = 'Control de ratones y teclados'; $s.Save()",
        lnk = ps_quote(SHORTCUT),
        t = ps_quote(&target.display().to_string()),
        d = ps_quote(&dir.display().to_string()),
        i = ps_quote(&format!("{},0", icon.display())),
    );
    let status = hidden(std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]))
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("no se pudo crear el acceso directo".into())
    }
}

fn remove_desktop_shortcuts(names: &[&str]) {
    for name in names {
        let _ = hidden(std::process::Command::new("powershell").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("Remove-Item -LiteralPath (Join-Path ({}) {}) -ErrorAction SilentlyContinue", desktop_shortcut_expr(), ps_quote(name)),
        ]))
        .status();
    }
}

fn start_menu_common() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs")
}

fn desktop_shortcut_expr() -> &'static str {
    "[Environment]::GetFolderPath('Desktop')"
}

fn reg(args: &[&str]) -> bool {
    hidden(std::process::Command::new("reg").args(args)).status().map(|s| s.success()).unwrap_or(false)
}

/// Stop the boot service if it is running (its exe may be about to be replaced).
fn stop_service() -> Result<bool, String> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).map_err(|e| e.to_string())?;
    let Ok(service) = manager.open_service(SERVICE_NAME, ServiceAccess::STOP | ServiceAccess::QUERY_STATUS) else {
        return Ok(false); // not installed
    };
    let stopped = || service.query_status().map(|s| s.current_state == ServiceState::Stopped).unwrap_or(true);
    if !stopped() {
        let _ = service.stop();
        for _ in 0..40 {
            if stopped() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    Ok(true)
}

fn copy_retry(from: &Path, to: &Path) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..20 {
        match std::fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("no se pudo copiar {}: {last}", to.display()))
}

fn wait_agent_stopped() {
    for _ in 0..30 {
        if !crate::agent::is_running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ------------------------------------------------------------------ install

/// Install (or update) from the running copy. Runs on a background thread;
/// asks for admin rights once. Returns the installed executable.
pub fn install(opts: Options) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let src = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    if opts.service && !src.join("mkultra-service.exe").exists() && !install_dir().join("mkultra-service.exe").exists() {
        return Err("falta mkultra-service.exe junto a la aplicación".into());
    }

    // The macro agent may be running from the installed copy we are replacing.
    let agent_was_running = crate::agent::is_running();
    if agent_was_running {
        crate::agent::request_stop();
        wait_agent_stopped();
    }

    let report = std::env::temp_dir().join(format!("mkultra-install-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&report);
    let args = format!("--install-elevated {} \"{}\"", if opts.service { "service" } else { "noservice" }, report.display());
    let code = run_as_admin(&exe, &args);
    let detail = std::fs::read_to_string(&report).unwrap_or_default();
    let _ = std::fs::remove_file(&report);
    match code {
        Ok(0) => {}
        Ok(_) => return Err(if detail.is_empty() { "la instalación falló".into() } else { detail }),
        Err(e) => {
            if agent_was_running {
                let _ = crate::agent::spawn_detached();
            }
            return Err(e);
        }
    }

    let target = install_dir().join("mkultra.exe");
    let icon = install_dir().join("mkultra.ico");
    remove_desktop_shortcuts(&OLD_SHORTCUTS);
    if opts.desktop {
        let _ = create_shortcut(desktop_shortcut_expr(), &target, &icon);
    }
    // Start with Windows from the installed copy (and re-point an existing entry).
    if opts.autostart || crate::settings::autostart_enabled() {
        crate::settings::set_autostart(true, opts.start_hidden, Some(&target));
    }
    if crate::agent::autostart_enabled() {
        crate::agent::set_autostart_for(true, &target);
    }
    if agent_was_running {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(&target).arg("--agent").creation_flags(0x0000_0008).spawn();
    }
    Ok(target)
}

/// `mkultra.exe --install [--no-service] [--no-autostart] [--desktop]`:
/// install without the window (one UAC prompt), then open the installed copy.
pub fn install_cli(args: &[String]) -> i32 {
    let has = |f: &str| args.iter().any(|a| a == f);
    let opts = Options {
        service: !has("--no-service"),
        autostart: !has("--no-autostart"),
        start_hidden: crate::settings::GuiSettings::load().start_hidden,
        desktop: has("--desktop"),
    };
    if crate::window::gui_running() {
        crate::window::signal(crate::window::QUIT_EVENT);
        for _ in 0..50 {
            if !crate::window::gui_running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    match install(opts) {
        Ok(exe) => {
            if !has("--no-launch") {
                let _ = std::process::Command::new(&exe).spawn();
            }
            0
        }
        Err(e) => {
            message(&format!("No se pudo instalar MK//ULTRA:

{e}"), MB_ICONWARNING);
            1
        }
    }
}

/// `--install-elevated <service|noservice> <report>`: the admin half.
pub fn install_elevated(args: &[String]) -> i32 {
    let want_service = args.first().map(String::as_str) == Some("service");
    let report = args.get(1).map(PathBuf::from);
    match install_files(want_service) {
        Ok(()) => 0,
        Err(e) => {
            if let Some(r) = report {
                let _ = std::fs::write(r, &e);
            }
            1
        }
    }
}

fn install_files(want_service: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let src = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;

    let had_service = stop_service()?;
    if !same_dir(&src, &dir) {
        copy_retry(&exe, &dir.join("mkultra.exe"))?;
        for name in ["mkultra-service.exe", "LICENSE", "README.md", "NOTICE.md"] {
            let from = src.join(name);
            if from.exists() {
                copy_retry(&from, &dir.join(name))?;
            }
        }
    }
    let icon = dir.join("mkultra.ico");
    std::fs::write(&icon, crate::window::icon_ico()).map_err(|e| e.to_string())?;

    // Boot service, registered from the installed location.
    let svc_exe = dir.join("mkultra-service.exe");
    if (want_service || had_service) && svc_exe.exists() {
        let ok = hidden(std::process::Command::new(&svc_exe).arg("install")).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return Err("los archivos se instalaron, pero el servicio de arranque no se pudo registrar".into());
        }
    }

    // "Apps" entry.
    let target = dir.join("mkultra.exe");
    let size_kb: u64 = std::fs::read_dir(&dir).map(|it| it.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>() / 1024).unwrap_or(0);
    let uninstall = format!("\"{}\" --uninstall", target.display());
    let values: [(&str, &str, String); 8] = [
        ("DisplayName", "REG_SZ", "MKUltra (MK//ULTRA)".into()),
        ("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION").into()),
        ("Publisher", "REG_SZ", "MKUltra contributors".into()),
        ("InstallLocation", "REG_SZ", dir.display().to_string()),
        ("DisplayIcon", "REG_SZ", icon.display().to_string()),
        ("UninstallString", "REG_SZ", uninstall),
        ("URLInfoAbout", "REG_SZ", "https://github.com/Romezzn/MKUltra".into()),
        ("EstimatedSize", "REG_DWORD", size_kb.to_string()),
    ];
    for (name, kind, value) in values {
        reg(&["add", UNINSTALL_KEY, "/v", name, "/t", kind, "/d", &value, "/f"]);
    }
    reg(&["add", UNINSTALL_KEY, "/v", "NoModify", "/t", "REG_DWORD", "/d", "1", "/f"]);
    reg(&["add", UNINSTALL_KEY, "/v", "NoRepair", "/t", "REG_DWORD", "/d", "1", "/f"]);

    for old in OLD_SHORTCUTS {
        let _ = std::fs::remove_file(start_menu_common().join(old));
    }
    create_shortcut(&ps_quote(&start_menu_common().display().to_string()), &target, &icon)?;
    Ok(())
}

// ---------------------------------------------------------------- uninstall

fn message(text: &str, flags: u32) -> i32 {
    let title = wide("MK//ULTRA");
    let body = wide(text);
    unsafe { MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), flags) }
}

/// `--uninstall` (from "Apps" or the settings panel).
pub fn uninstall() -> i32 {
    let q = "¿Desinstalar MK//ULTRA?\n\nSe quitan la aplicación, el servicio de arranque, los accesos directos y el inicio con Windows.\n\
             Tu configuración y las copias de seguridad de C:\\ProgramData\\MKUltra se conservan.";
    if message(q, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return 1;
    }
    // Close the running app and the macro agent (they lock the files).
    crate::window::signal(crate::window::QUIT_EVENT);
    if crate::agent::is_running() {
        crate::agent::request_stop();
        wait_agent_stopped();
    }
    crate::settings::set_autostart(false, false, None);
    crate::agent::set_autostart(false);
    remove_desktop_shortcuts(&[SHORTCUT]);
    remove_desktop_shortcuts(&OLD_SHORTCUTS);
    std::thread::sleep(Duration::from_millis(800));

    let result = if unsafe { IsUserAnAdmin() } != 0 {
        Ok(uninstall_elevated())
    } else {
        std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| run_as_admin(&exe, "--uninstall-elevated")).map(|c| c as i32)
    };
    match result {
        Ok(0) => {
            message("MK//ULTRA se ha desinstalado.", MB_ICONINFORMATION);
            0
        }
        Ok(_) => {
            message("La desinstalación no se completó. Vuelve a intentarlo.", MB_ICONWARNING);
            1
        }
        Err(e) => {
            message(&format!("No se desinstaló: {e}"), MB_ICONWARNING);
            1
        }
    }
}

/// `--uninstall-elevated`: the admin half.
pub fn uninstall_elevated() -> i32 {
    let mut ok = true;
    if let Ok(manager) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) {
        if let Ok(service) = manager.open_service(SERVICE_NAME, ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS) {
            let _ = stop_service();
            ok &= service.delete().is_ok();
        }
    }
    reg(&["delete", UNINSTALL_KEY, "/f"]);
    for name in std::iter::once(SHORTCUT).chain(OLD_SHORTCUTS) {
        let _ = std::fs::remove_file(start_menu_common().join(name));
    }

    // The files: deleted by a detached cmd once this process (and the
    // non-elevated parent, which may be the installed exe) have exited.
    let dir = install_dir();
    if dir.join("mkultra.exe").exists() || dir.exists() {
        use std::os::windows::process::CommandExt;
        let script = format!("ping 127.0.0.1 -n 4 > nul & rmdir /S /Q \"{}\"", dir.display());
        let _ = std::process::Command::new("cmd").raw_arg(format!("/C {script}")).creation_flags(NO_WINDOW | 0x0000_0008).spawn();
    }
    if ok {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcut_is_created_in_a_given_folder() {
        let dir = std::env::temp_dir().join(format!("mkultra-lnk-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = std::env::current_exe().unwrap();
        let icon = dir.join("mkultra.ico");
        std::fs::write(&icon, crate::window::icon_ico()).unwrap();
        super::create_shortcut(&super::ps_quote(&dir.display().to_string()), &exe, &icon).unwrap();
        assert!(dir.join(super::SHORTCUT).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
