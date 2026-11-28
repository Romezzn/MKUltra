// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Every mouse and keyboard on the bus, of any brand.
//!
//! HID interfaces are grouped back into physical devices. Each device gets the
//! best-scoring OpenMouse driver among its interfaces, if one exists; devices
//! without a driver are still listed (they just cannot be configured).
//! Logitech HID++ devices are left to MKUltra's native HID++ code, which
//! covers more of them (onboard memory, G-keys, macros...).

use std::collections::{BTreeMap, HashMap};

use hidapi::HidApi;
use serde_json::Value;

use super::engine::{Engine, EngineError, OpenInfo, Result};
use super::hidinfo::{scan_interfaces, HidInterface, InputKind};
use crate::config::GenericConfig;

#[derive(Debug, Clone, PartialEq)]
pub struct GenericDevice {
    /// Stable identity: `vvvv:pppp#serial`.
    pub key: String,
    pub name: String,
    pub manufacturer: String,
    pub kind: InputKind,
    pub vendor_id: u16,
    pub product_id: u16,
    /// The OpenMouse driver's brand, when one claims the device.
    pub brand: Option<String>,
    /// Interface its driver talks to.
    pub driver: Option<u32>,
    pub interfaces: Vec<u32>,
}

impl GenericDevice {
    pub fn configurable(&self) -> bool {
        self.driver.is_some()
    }
}

/// Logitech HID++ interfaces: handled natively by `discovery`.
fn is_native_hidpp(i: &HidInterface) -> bool {
    i.vendor_id == crate::discovery::LOGITECH_VID
        && i.collections.iter().any(|c| (c.usage_page == 0xff00 && matches!(c.usage, 1 | 2)) || c.usage_page == 0xff43)
}

fn infer_kind(name: &str, ifaces: &[&HidInterface]) -> Option<InputKind> {
    let has = |page: u16, usage: u16| ifaces.iter().any(|i| i.collections.iter().any(|c| c.usage_page == page && c.usage == usage));
    let (mouse, keyboard) = (has(0x01, 0x02), has(0x01, 0x06));
    let n = name.to_lowercase();
    let says_keyboard = ["keyboard", "teclado", "keeb", " kb"].iter().any(|w| n.contains(w));
    let says_mouse = ["mouse", "ratón", "raton", "mice"].iter().any(|w| n.contains(w));
    match (mouse, keyboard) {
        (true, true) if says_keyboard && !says_mouse => Some(InputKind::Keyboard),
        (true, _) => Some(InputKind::Mouse),
        (false, true) => Some(InputKind::Keyboard),
        _ => None,
    }
}

pub struct Universal {
    api: HidApi,
    pub engine: Engine,
    handles: HashMap<String, u32>,
    next: u32,
    ifaces: Vec<HidInterface>,
    devices: Vec<GenericDevice>,
    open: HashMap<String, OpenInfo>,
    /// Also route Logitech HID++ devices through OpenMouse (testing).
    include_hidpp: bool,
}

impl Universal {
    pub fn new() -> Result<Self> {
        Ok(Self {
            api: HidApi::new().map_err(|e| EngineError::Driver(e.to_string()))?,
            engine: Engine::new()?,
            handles: HashMap::new(),
            next: 1,
            ifaces: Vec::new(),
            devices: Vec::new(),
            open: HashMap::new(),
            include_hidpp: std::env::var("MKULTRA_OPENMOUSE_ALL").is_ok_and(|v| v == "1"),
        })
    }

    /// Re-read the bus. Returns (added, removed) device keys.
    pub fn rescan(&mut self) -> (Vec<String>, Vec<String>) {
        let _ = self.api.refresh_devices();
        let mut list = scan_interfaces(&self.api);
        for i in &mut list {
            let k = i.key();
            let h = *self.handles.entry(k).or_insert_with(|| {
                let h = self.next;
                self.next += 1;
                h
            });
            i.handle = h;
        }
        if let Err(e) = self.engine.set_interfaces(&list) {
            log::warn!("openmouse: {e}");
        }

        // Products with a native HID++ interface are entirely native.
        let native: Vec<(u16, u16)> = if self.include_hidpp {
            Vec::new()
        } else {
            list.iter().filter(|i| is_native_hidpp(i)).map(|i| (i.vendor_id, i.product_id)).collect()
        };
        let mut groups: BTreeMap<String, Vec<&HidInterface>> = BTreeMap::new();
        for i in &list {
            if native.contains(&(i.vendor_id, i.product_id)) {
                continue;
            }
            let serial = if i.serial.is_empty() { "-".to_string() } else { i.serial.clone() };
            groups.entry(format!("{:04x}:{:04x}#{serial}", i.vendor_id, i.product_id)).or_default().push(i);
        }
        let mut devices = Vec::new();
        for (key, ifaces) in groups {
            let best = ifaces
                .iter()
                .filter_map(|i| self.engine.driver_for(i.handle).map(|d| (i.handle, d)))
                .max_by_key(|(_, d)| d.score);
            let name = ifaces.iter().map(|i| i.product_name.trim()).find(|n| !n.is_empty()).unwrap_or("Dispositivo HID").to_string();
            let kind = match &best {
                Some((_, d)) if d.kind == "keyboard" => Some(InputKind::Keyboard),
                Some((_, d)) if d.kind == "mouse" => infer_kind(&name, &ifaces).or(Some(InputKind::Mouse)),
                _ => infer_kind(&name, &ifaces),
            };
            let Some(kind) = kind else { continue }; // not a mouse or keyboard
            devices.push(GenericDevice {
                key,
                name,
                manufacturer: ifaces.iter().map(|i| i.manufacturer.trim()).find(|n| !n.is_empty()).unwrap_or("").to_string(),
                kind,
                vendor_id: ifaces[0].vendor_id,
                product_id: ifaces[0].product_id,
                brand: best.as_ref().map(|(_, d)| d.brand.clone()),
                driver: best.map(|(h, _)| h),
                interfaces: ifaces.iter().map(|i| i.handle).collect(),
            });
        }

        let old: Vec<String> = self.devices.iter().map(|d| d.key.clone()).collect();
        let new: Vec<String> = devices.iter().map(|d| d.key.clone()).collect();
        let added = new.iter().filter(|k| !old.contains(k)).cloned().collect();
        let removed: Vec<String> = old.iter().filter(|k| !new.contains(k)).cloned().collect();
        for k in &removed {
            self.open.remove(k);
        }
        // A device whose driver interface changed must be reopened.
        for d in &devices {
            if self.devices.iter().find(|o| o.key == d.key).is_some_and(|o| o.driver != d.driver) {
                self.open.remove(&d.key);
            }
        }
        self.ifaces = list;
        self.devices = devices;
        (added, removed)
    }

    pub fn devices(&self) -> &[GenericDevice] {
        &self.devices
    }

    pub fn device(&self, key: &str) -> Option<&GenericDevice> {
        self.devices.iter().find(|d| d.key == key)
    }

    /// Open the device with its driver (once).
    pub fn open(&mut self, key: &str) -> Result<OpenInfo> {
        if let Some(info) = self.open.get(key) {
            return Ok(info.clone());
        }
        let dev = self.device(key).ok_or_else(|| EngineError::Driver("dispositivo desconectado".into()))?;
        let h = dev.driver.ok_or_else(|| EngineError::Driver("no hay driver de OpenMouse para este dispositivo".into()))?;
        let info = self.engine.open(h)?;
        // OpenMouse always reads the status right after connecting, and
        // several drivers resolve state there (e.g. the receiver slot of a
        // wireless Logitech mouse); setters can misfire without it.
        if info.methods.iter().any(|m| m == "readStatus") {
            if let Err(e) = self.engine.status(h) {
                log::debug!("openmouse: first readStatus of {key}: {e}");
            }
        }
        self.open.insert(key.to_string(), info.clone());
        Ok(info)
    }

    pub fn opened(&self, key: &str) -> Option<&OpenInfo> {
        self.open.get(key)
    }

    /// Forget an open driver (e.g. after the device stopped answering).
    pub fn reset(&mut self, key: &str) {
        if self.open.remove(key).is_some() {
            if let Some(h) = self.device(key).and_then(|d| d.driver) {
                self.engine.close(h);
            }
        }
    }

    pub fn status(&mut self, key: &str) -> Result<Value> {
        self.open(key)?;
        let h = self.device(key).and_then(|d| d.driver).unwrap_or(0);
        self.engine.status(h)
    }

    pub fn call(&mut self, key: &str, method: &str, args: Value) -> Result<Value> {
        let info = self.open(key)?;
        if !info.methods.iter().any(|m| m == method) {
            return Err(EngineError::Driver(format!("el driver no tiene {method}()")));
        }
        let h = self.device(key).and_then(|d| d.driver).unwrap_or(0);
        self.engine.call(h, method, args)
    }

    /// Replay a saved configuration. Returns (applied, failed) descriptions.
    pub fn apply(&mut self, key: &str, cfg: &GenericConfig) -> (Vec<String>, Vec<String>) {
        let (mut ok, mut failed) = (Vec::new(), Vec::new());
        for c in &cfg.calls {
            match self.call(key, &c.method, c.args.clone()) {
                Ok(_) => ok.push(format!("{}({})", c.method, args_text(&c.args))),
                Err(e) => failed.push(format!("{}: {e}", c.method)),
            }
        }
        (ok, failed)
    }

    pub fn pump(&mut self) {
        self.engine.pump();
    }
}

fn args_text(v: &Value) -> String {
    match v {
        Value::Array(a) => a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}
