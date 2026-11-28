// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Service status (no admin needed) and elevated install/uninstall/start/stop.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use windows_service::service::{ServiceAccess, ServiceState};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

pub const SERVICE_NAME: &str = "MKUltra";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvcState {
    NotInstalled,
    Stopped,
    Starting,
    Running,
    Stopping,
    Unknown,
}

impl SvcState {
    pub fn label(&self) -> &'static str {
        match self {
            SvcState::NotInstalled => "NO INSTALADO",
            SvcState::Stopped => "DETENIDO",
            SvcState::Starting => "INICIANDO",
            SvcState::Running => "ACTIVO",
            SvcState::Stopping => "DETENIENDO",
            SvcState::Unknown => "DESCONOCIDO",
        }
    }
}

pub fn query() -> SvcState {
    let Ok(manager) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) else {
        return SvcState::Unknown;
    };
    let Ok(service) = manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS) else {
        return SvcState::NotInstalled;
    };
    match service.query_status().map(|s| s.current_state) {
        Ok(ServiceState::Running) => SvcState::Running,
        Ok(ServiceState::Stopped) => SvcState::Stopped,
        Ok(ServiceState::StartPending) => SvcState::Starting,
        Ok(ServiceState::StopPending) => SvcState::Stopping,
        _ => SvcState::Unknown,
    }
}

/// The executable the installed service runs.
pub fn installed_exe() -> Option<PathBuf> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).ok()?;
    let service = manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_CONFIG).ok()?;
    Some(service.query_config().ok()?.executable_path)
}

/// The installed service is not the one that ships with this app: its file is
/// missing or its contents differ from `mkultra-service.exe` next to the app.
pub fn needs_update() -> bool {
    let (Some(bundled), Some(installed)) = (service_exe(), installed_exe()) else { return false };
    let norm = |p: &PathBuf| p.to_string_lossy().trim_matches('"').to_lowercase();
    if norm(&bundled) == norm(&installed) {
        return false;
    }
    match (std::fs::read(&bundled), std::fs::read(PathBuf::from(installed.to_string_lossy().trim_matches('"')))) {
        (Ok(a), Ok(b)) => a != b,
        (Ok(_), Err(_)) => true,
        _ => false,
    }
}

pub fn service_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join("mkultra-service.exe");
    candidate.exists().then_some(candidate)
}

/// Run `mkultra-service.exe <verb>` elevated (UAC prompt) on a background
/// thread; the outcome lands in `result`.
pub fn run_elevated(verb: &'static str, result: Arc<Mutex<Option<Result<(), String>>>>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let outcome = (|| {
            let exe = service_exe().ok_or("no encuentro mkultra-service.exe junto a la aplicación")?;
            let script = format!(
                "$p = Start-Process -FilePath '{}' -ArgumentList '{}' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode",
                exe.display().to_string().replace('\'', "''"),
                verb
            );
            let status = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .creation_flags_hidden()
                .status()
                .map_err(|e| e.to_string())?;
            if status.success() {
                Ok(())
            } else {
                Err(format!("la operación '{verb}' falló o se canceló (código {:?})", status.code()))
            }
        })();
        *result.lock().unwrap() = Some(outcome.map_err(|e: String| e));
        ctx.request_repaint();
    });
}

trait HiddenWindow {
    fn creation_flags_hidden(&mut self) -> &mut Self;
}

impl HiddenWindow for std::process::Command {
    fn creation_flags_hidden(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        self.creation_flags(CREATE_NO_WINDOW)
    }
}

#[cfg(test)]
mod tests {
    /// Read-only check against this machine's real service.
    #[test]
    #[ignore]
    fn report_update_state() {
        println!("installed={:?} bundled={:?} needs_update={}", super::installed_exe(), super::service_exe(), super::needs_update());
    }
}
