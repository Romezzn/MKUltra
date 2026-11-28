// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Persistent configuration shared by the service and the GUI.
//!
//! Lives in `%ProgramData%\MKUltra\config.json` so the service (LocalSystem)
//! can read it before anyone signs in; the installer grants Users write access.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::hidpp::WheelMode;
use crate::lighting::{LightEffect, Rgb};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    /// Keyed by `LogiDevice::key()`.
    #[serde(default)]
    pub devices: BTreeMap<String, DeviceConfig>,
    /// Devices of any brand handled by an OpenMouse driver, keyed by
    /// `openmouse::GenericDevice::key`.
    #[serde(default)]
    pub generic: BTreeMap<String, GenericConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self { version: CONFIG_VERSION, devices: BTreeMap::new(), generic: BTreeMap::new() }
    }
}

/// Settings for a device driven by an OpenMouse driver: the driver calls
/// that reproduce them (e.g. `setDpi(1600)`), replayed in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenericConfig {
    pub name: String,
    #[serde(default = "yes")]
    pub enforce: bool,
    #[serde(default)]
    pub calls: Vec<GenericCall>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenericCall {
    pub method: String,
    /// Arguments, as a JSON array.
    pub args: serde_json::Value,
}

impl GenericConfig {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), enforce: true, calls: Vec::new() }
    }
    /// Record a setting: replaces an earlier call to the same method and
    /// moves it last, so replay keeps the user's order.
    pub fn set(&mut self, method: &str, args: serde_json::Value) {
        self.calls.retain(|c| c.method != method);
        self.calls.push(GenericCall { method: method.to_string(), args });
    }
    pub fn get(&self, method: &str) -> Option<&serde_json::Value> {
        self.calls.iter().find(|c| c.method == method).map(|c| &c.args)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub name: String,
    /// The service enforces this configuration at boot and on reconnect.
    #[serde(default = "yes")]
    pub enforce: bool,
    /// Mice: put the device in host (software) mode so live settings apply.
    #[serde(default)]
    pub software_control: bool,
    #[serde(default)]
    pub dpi: Option<u16>,
    #[serde(default)]
    pub report_rate_hz: Option<u16>,
    #[serde(default)]
    pub wheel: Option<WheelMode>,
    #[serde(default)]
    pub brightness: Option<u16>,
    /// 0x8070 zones by index.
    #[serde(default)]
    pub zones: BTreeMap<u8, LightEffect>,
    /// 0x8071 clusters by index.
    #[serde(default)]
    pub clusters: BTreeMap<u8, LightEffect>,
    /// 0x8081 per-key lighting; takes priority over `clusters`.
    #[serde(default)]
    pub per_key: Option<PerKey>,
    /// 0x4522: HID usages the keyboard should ignore (e.g. the Windows key).
    #[serde(default)]
    pub disabled_keys: Vec<u8>,
    /// G-key software macros, keyed by `macros::macro_key(bank, gkey)`.
    /// Executed by the user-session agent (`mkultra.exe --agent`).
    #[serde(default)]
    pub macros: BTreeMap<String, crate::macros::Macro>,
}

fn yes() -> bool {
    true
}

impl DeviceConfig {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            enforce: true,
            software_control: false,
            dpi: None,
            report_rate_hz: None,
            wheel: None,
            brightness: None,
            zones: BTreeMap::new(),
            clusters: BTreeMap::new(),
            per_key: None,
            disabled_keys: Vec::new(),
            macros: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerKey {
    pub base: Rgb,
    #[serde(default)]
    pub keys: BTreeMap<u8, Rgb>,
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("MKUltra")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

impl Config {
    pub fn load() -> Config {
        Self::load_from(&config_path())
    }

    pub fn load_from(path: &std::path::Path) -> Config {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log::error!("config {} unreadable: {e}", path.display());
                Config::default()
            }),
            Err(_) => Config::default(),
        }
    }

    /// Atomic save: write a sibling temp file, then rename over the original.
    pub fn save(&self) -> std::io::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, &path)
    }
}
