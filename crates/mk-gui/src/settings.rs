// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Per-user app preferences (window behaviour, start with Windows), kept in
//! `%LOCALAPPDATA%\MKUltra\gui.json`. Device settings live elsewhere
//! (`mk_core::config`), shared with the service.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiSettings {
    /// ✕ hides the window into the tray instead of quitting.
    pub close_to_tray: bool,
    /// — hides into the tray instead of minimizing to the taskbar.
    pub minimize_to_tray: bool,
    /// When started with Windows, start hidden in the tray.
    pub start_hidden: bool,
    /// Offer to install when running a portable copy.
    pub ask_install: bool,
}

impl Default for GuiSettings {
    fn default() -> Self {
        Self { close_to_tray: true, minimize_to_tray: false, start_hidden: true, ask_install: true }
    }
}

fn path() -> PathBuf {
    if let Ok(p) = std::env::var("MKULTRA_GUI_SETTINGS") {
        return PathBuf::from(p);
    }
    let base = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    base.join("MKUltra").join("gui.json")
}

impl GuiSettings {
    pub fn load() -> Self {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = path();
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(p, serde_json::to_vec_pretty(self).unwrap_or_default())
    }
}

// --------------------------------------------------------- start with Windows

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "MKUltra";

fn reg(args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg").args(args).creation_flags(0x0800_0000).output().ok()
}

/// The command line registered to start the app with Windows, if any.
pub fn autostart_command() -> Option<String> {
    let out = reg(&["query", RUN_KEY, "/v", RUN_VALUE])?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.trim_start().starts_with(RUN_VALUE))?;
    line.split_once("REG_SZ").map(|(_, v)| v.trim().to_string())
}

pub fn autostart_enabled() -> bool {
    autostart_command().is_some()
}

/// Register (or remove) the app in the user's Run key. `exe` defaults to the
/// running executable.
pub fn set_autostart(on: bool, hidden: bool, exe: Option<&std::path::Path>) -> bool {
    let ok = if on {
        let exe = exe.map(|p| p.to_path_buf()).or_else(|| std::env::current_exe().ok()).unwrap_or_default();
        let cmd = format!("\"{}\"{}", exe.display(), if hidden { " --minimized" } else { "" });
        reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &cmd, "/f"])
    } else {
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])
    };
    ok.is_some_and(|o| o.status.success())
}
