// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. HID++ feature layouts cross-checked against the OpenMouse drivers
// (mouse-protocol / keyboard-protocol, AGPL-3.0-or-later). See NOTICE.md.

//! HID++ 2.0 device: feature discovery and the features MKUltra drives.
//!
//! Byte layouts follow Logitech's public HID++ 2.0 documentation, Solaar and
//! the OpenMouse protocol drivers (see vendor/ for the TypeScript reference).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{HidppError, Result};
use crate::lighting::{LightEffect, Rgb};
use crate::transport::Transport;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1200);
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(400);

pub mod feature {
    pub const ROOT: u16 = 0x0000;
    pub const FEATURE_SET: u16 = 0x0001;
    pub const DEVICE_INFO: u16 = 0x0003;
    pub const DEVICE_NAME: u16 = 0x0005;
    pub const BATTERY_VOLTAGE: u16 = 0x1001;
    pub const UNIFIED_BATTERY: u16 = 0x1004;
    pub const ADJUSTABLE_DPI: u16 = 0x2201;
    pub const HIRES_WHEEL: u16 = 0x2121;
    pub const DISABLE_KEYS_BY_USAGE: u16 = 0x4522;
    pub const GKEYS: u16 = 0x8010;
    pub const MKEYS: u16 = 0x8020;
    pub const MR: u16 = 0x8030;
    pub const BRIGHTNESS: u16 = 0x8040;
    pub const REPORT_RATE: u16 = 0x8060;
    pub const COLOR_LED_EFFECTS: u16 = 0x8070;
    pub const RGB_EFFECTS: u16 = 0x8071;
    pub const PER_KEY_LIGHTING_V2: u16 = 0x8081;
    pub const ONBOARD_PROFILES: u16 = 0x8100;
}

pub fn feature_name(id: u16) -> &'static str {
    match id {
        0x0000 => "Root",
        0x0001 => "Feature set",
        0x0003 => "Device information",
        0x0005 => "Device name",
        0x0020 => "Config change",
        0x1001 => "Battery voltage",
        0x1004 => "Unified battery",
        0x1d4b => "Wireless status",
        0x1b04 => "Reprogrammable controls",
        0x1bc0 => "Report HID usages",
        0x2121 => "Hi-res wheel",
        0x2201 => "Adjustable DPI",
        0x2202 => "Extended DPI",
        0x4522 => "Disable keys by usage",
        0x4540 => "Keyboard layout",
        0x8010 => "G-keys",
        0x8020 => "M-keys",
        0x8030 => "MR key",
        0x8040 => "Brightness",
        0x8060 => "Report rate",
        0x8070 => "Color LED effects",
        0x8071 => "RGB effects",
        0x8081 => "Per-key lighting",
        0x8100 => "Onboard profiles",
        0x8110 => "Mouse button spy",
        _ => "",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnboardMode {
    Onboard,
    Host,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Effect {
    pub index: u8,
    pub id: u16,
    pub period: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedZone {
    pub index: u8,
    pub location: u16,
    pub effects: Vec<Effect>,
}

impl LedZone {
    pub fn name(&self) -> String {
        match self.location {
            0x0001 => "Principal".into(),
            0x0002 => "Logo".into(),
            0x0005 => "Combinada".into(),
            other => format!("Zona {} (0x{other:04x})", self.index + 1),
        }
    }
    pub fn supports(&self, effect: &LightEffect) -> bool {
        effect.effect_ids().iter().any(|id| self.effects.iter().any(|e| e.id == *id))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub millivolts: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WheelMode {
    pub hires: bool,
    pub inverted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Capabilities {
    pub dpi_options: Vec<u16>,
    pub report_rates_hz: Vec<u16>,
    pub color_led_zones: Vec<LedZone>,
    pub rgb_clusters: Vec<LedZone>,
    pub per_key_zones: Vec<u8>,
    pub brightness_range: Option<(u16, u16)>,
    pub onboard_profiles: bool,
    pub hires_wheel: bool,
    pub gkeys: Option<u8>,
    pub mkeys: Option<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Status {
    pub battery: Option<Battery>,
    pub dpi: Option<u16>,
    pub report_rate_hz: Option<u16>,
    pub onboard_mode: Option<OnboardMode>,
    pub brightness: Option<u16>,
    pub wheel: Option<WheelMode>,
}

pub struct LogiDevice {
    pub transport: Arc<Transport>,
    pub index: u8,
    pub product_id: u16,
    pub via_receiver: bool,
    features: Mutex<HashMap<u16, u8>>,
    pub feature_list: Vec<u16>,
    pub name: String,
    pub unit_id: String,
    pub kind: DeviceKind,
    pub caps: Capabilities,
}

impl LogiDevice {
    /// Connect to the HID++ 2.0 device at `index` behind `transport`.
    pub fn connect(transport: Arc<Transport>, index: u8, product_id: u16, via_receiver: bool) -> Result<Self> {
        // Root.getFeature(FEATURE_SET) doubles as the "is anybody there" probe.
        let reply = transport.request(index, 0, 0, &[0x00, 0x01], PROBE_TIMEOUT)?;
        let mut dev = LogiDevice {
            transport,
            index,
            product_id,
            via_receiver,
            features: Mutex::new(HashMap::new()),
            feature_list: Vec::new(),
            name: String::new(),
            unit_id: String::new(),
            kind: DeviceKind::Other,
            caps: Capabilities::default(),
        };
        let fs_index = reply[0];
        if fs_index != 0 {
            let count = dev.call(fs_index, 0, &[])?[0];
            let mut map = HashMap::new();
            for i in 0..=count {
                let r = dev.call(fs_index, 1, &[i])?;
                let id = u16::from_be_bytes([r[0], r[1]]);
                map.insert(id, i);
                dev.feature_list.push(id);
            }
            *dev.features.lock().unwrap() = map;
        }
        dev.name = dev.read_name().unwrap_or_else(|_| format!("Logitech 0x{product_id:04x}"));
        dev.unit_id = dev.read_unit_id().unwrap_or_default();
        dev.kind = dev.detect_kind();
        dev.caps = dev.read_capabilities();
        Ok(dev)
    }

    /// Stable key used in the configuration file.
    pub fn key(&self) -> String {
        if self.unit_id.is_empty() {
            format!("{}#{:04x}", self.name, self.product_id)
        } else {
            format!("{}#{}", self.name, self.unit_id)
        }
    }

    pub fn has(&self, id: u16) -> bool {
        self.features.lock().unwrap().contains_key(&id)
    }

    fn index_of(&self, id: u16) -> Result<u8> {
        if id == feature::ROOT {
            return Ok(0);
        }
        self.features.lock().unwrap().get(&id).copied().ok_or(HidppError::Unsupported(id))
    }

    fn call(&self, feature_index: u8, function: u8, params: &[u8]) -> Result<Vec<u8>> {
        self.transport.request(self.index, feature_index, function, params, DEFAULT_TIMEOUT)
    }

    /// Call a function on a feature by its id.
    pub fn feature_call(&self, id: u16, function: u8, params: &[u8]) -> Result<Vec<u8>> {
        let idx = self.index_of(id)?;
        self.call(idx, function, params)
    }

    pub fn ping(&self) -> bool {
        self.transport.request(self.index, 0, 1, &[0, 0, 0x5a], PROBE_TIMEOUT).is_ok()
    }

    fn read_name(&self) -> Result<String> {
        let len = self.feature_call(feature::DEVICE_NAME, 0, &[])?[0] as usize;
        let mut bytes = Vec::new();
        while bytes.len() < len {
            let chunk = self.feature_call(feature::DEVICE_NAME, 1, &[bytes.len() as u8])?;
            let take = (len - bytes.len()).min(chunk.len());
            if take == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..take]);
        }
        Ok(String::from_utf8_lossy(&bytes).trim_end_matches('\0').trim().to_string())
    }

    fn read_unit_id(&self) -> Result<String> {
        let r = self.feature_call(feature::DEVICE_INFO, 0, &[])?;
        Ok(r[1..5].iter().map(|b| format!("{b:02X}")).collect())
    }

    fn detect_kind(&self) -> DeviceKind {
        if let Ok(r) = self.feature_call(feature::DEVICE_NAME, 2, &[]) {
            match r[0] {
                0 => return DeviceKind::Keyboard,
                3 | 4 | 5 => return DeviceKind::Mouse,
                _ => {}
            }
        }
        if self.has(feature::ADJUSTABLE_DPI) || self.has(0x2202) {
            DeviceKind::Mouse
        } else if self.has(feature::PER_KEY_LIGHTING_V2) || self.has(feature::GKEYS) || self.has(0x4540) {
            DeviceKind::Keyboard
        } else {
            DeviceKind::Other
        }
    }

    fn read_capabilities(&self) -> Capabilities {
        let mut caps = Capabilities::default();
        if self.has(feature::ADJUSTABLE_DPI) {
            caps.dpi_options = self.read_dpi_list().unwrap_or_default();
        }
        if self.has(feature::REPORT_RATE) {
            if let Ok(r) = self.feature_call(feature::REPORT_RATE, 0, &[]) {
                caps.report_rates_hz = (0..8)
                    .filter(|bit| r[0] & (1 << bit) != 0)
                    .map(|bit| (1000 / (bit + 1)) as u16)
                    .collect();
                caps.report_rates_hz.sort_unstable();
            }
        }
        if self.has(feature::COLOR_LED_EFFECTS) {
            caps.color_led_zones = self.read_color_led_zones().unwrap_or_default();
        }
        if self.has(feature::RGB_EFFECTS) {
            caps.rgb_clusters = self.read_rgb_clusters().unwrap_or_default();
        }
        if self.has(feature::PER_KEY_LIGHTING_V2) {
            caps.per_key_zones = self.read_per_key_zones().unwrap_or_default();
        }
        if self.has(feature::BRIGHTNESS) {
            if let Ok(r) = self.feature_call(feature::BRIGHTNESS, 0, &[]) {
                let max = u16::from_be_bytes([r[0], r[1]]);
                let min = u16::from_be_bytes([r[4], r[5]]);
                caps.brightness_range = Some((min, max.max(1)));
            }
        }
        caps.onboard_profiles = self.has(feature::ONBOARD_PROFILES);
        caps.hires_wheel = self.has(feature::HIRES_WHEEL);
        if self.has(feature::GKEYS) {
            caps.gkeys = self.feature_call(feature::GKEYS, 0, &[]).ok().map(|r| r[0]);
        }
        if self.has(feature::MKEYS) {
            caps.mkeys = self.feature_call(feature::MKEYS, 0, &[]).ok().map(|r| r[0]);
        }
        caps
    }

    // ---------------------------------------------------------------- status

    pub fn read_status(&self) -> Status {
        Status {
            battery: self.read_battery().ok().flatten(),
            dpi: self.read_dpi().ok(),
            report_rate_hz: self.read_report_rate().ok(),
            onboard_mode: self.read_onboard_mode().ok(),
            brightness: self.read_brightness().ok(),
            wheel: self.read_wheel().ok(),
        }
    }

    pub fn read_battery(&self) -> Result<Option<Battery>> {
        if self.has(feature::UNIFIED_BATTERY) {
            let r = self.feature_call(feature::UNIFIED_BATTERY, 1, &[])?;
            return Ok(Some(Battery { percent: r[0], charging: matches!(r[2], 1 | 2), millivolts: None }));
        }
        if self.has(feature::BATTERY_VOLTAGE) {
            let r = self.feature_call(feature::BATTERY_VOLTAGE, 0, &[])?;
            let mv = u16::from_be_bytes([r[0], r[1]]);
            return Ok(Some(Battery { percent: voltage_to_percent(mv), charging: r[2] & 0x80 != 0, millivolts: Some(mv) }));
        }
        Ok(None)
    }

    // ------------------------------------------------------------------- DPI

    fn read_dpi_list(&self) -> Result<Vec<u16>> {
        let r = self.feature_call(feature::ADJUSTABLE_DPI, 1, &[0])?;
        let bytes = &r[1..];
        let mut out: Vec<u16> = Vec::new();
        let mut i = 0;
        while i + 1 < bytes.len() {
            let v = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
            if v == 0 {
                break;
            }
            if v >> 13 == 0b111 {
                let step = v & 0x1fff;
                let last = if i + 3 < bytes.len() { u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) } else { 0 };
                let Some(&first) = out.last() else { break };
                if step == 0 || last <= first {
                    break;
                }
                let mut d = first + step;
                while d <= last {
                    out.push(d);
                    d += step;
                }
                i += 4;
            } else {
                out.push(v);
                i += 2;
            }
        }
        Ok(out)
    }

    pub fn read_dpi(&self) -> Result<u16> {
        let r = self.feature_call(feature::ADJUSTABLE_DPI, 2, &[0])?;
        Ok(u16::from_be_bytes([r[1], r[2]]))
    }

    pub fn set_dpi(&self, dpi: u16) -> Result<u16> {
        let [hi, lo] = dpi.to_be_bytes();
        self.feature_call(feature::ADJUSTABLE_DPI, 3, &[0, hi, lo])?;
        self.read_dpi()
    }

    // ----------------------------------------------------------- report rate

    pub fn read_report_rate(&self) -> Result<u16> {
        let r = self.feature_call(feature::REPORT_RATE, 1, &[])?;
        if r[0] == 0 {
            return Err(HidppError::Other("unknown report rate".into()));
        }
        Ok((1000 / r[0] as u16) as u16)
    }

    pub fn set_report_rate(&self, hz: u16) -> Result<u16> {
        let ms = (1000 / hz.max(1)).clamp(1, 8) as u8;
        self.feature_call(feature::REPORT_RATE, 2, &[ms])?;
        self.read_report_rate()
    }

    // -------------------------------------------------------- onboard memory

    pub fn read_onboard_mode(&self) -> Result<OnboardMode> {
        let r = self.feature_call(feature::ONBOARD_PROFILES, 2, &[])?;
        Ok(if r[0] == 2 { OnboardMode::Host } else { OnboardMode::Onboard })
    }

    pub fn set_onboard_mode(&self, mode: OnboardMode) -> Result<()> {
        let v = match mode {
            OnboardMode::Onboard => 1,
            OnboardMode::Host => 2,
        };
        self.feature_call(feature::ONBOARD_PROFILES, 1, &[v])?;
        Ok(())
    }

    // ------------------------------------------------------------ brightness

    pub fn read_brightness(&self) -> Result<u16> {
        let r = self.feature_call(feature::BRIGHTNESS, 1, &[])?;
        Ok(u16::from_be_bytes([r[0], r[1]]))
    }

    pub fn set_brightness(&self, value: u16) -> Result<()> {
        let [hi, lo] = value.to_be_bytes();
        self.feature_call(feature::BRIGHTNESS, 2, &[hi, lo])?;
        Ok(())
    }

    // ----------------------------------------------------------------- wheel

    pub fn read_wheel(&self) -> Result<WheelMode> {
        let r = self.feature_call(feature::HIRES_WHEEL, 1, &[])?;
        Ok(WheelMode { hires: r[0] & 0x02 != 0, inverted: r[0] & 0x04 != 0 })
    }

    pub fn set_wheel(&self, mode: WheelMode) -> Result<()> {
        let current = self.feature_call(feature::HIRES_WHEEL, 1, &[])?[0];
        let mut v = current & !0x06;
        if mode.hires {
            v |= 0x02;
        }
        if mode.inverted {
            v |= 0x04;
        }
        self.feature_call(feature::HIRES_WHEEL, 2, &[v])?;
        Ok(())
    }

    // ----------------------------------------------------------------- G-keys

    /// 0x8010: when enabled, G-keys stop running their onboard binding and
    /// report presses as HID++ notifications instead.
    pub fn set_gkey_software(&self, enabled: bool) -> Result<()> {
        self.feature_call(feature::GKEYS, 2, &[enabled as u8])?;
        Ok(())
    }

    /// Index of a feature in this device's table, if present.
    pub fn feature_index(&self, id: u16) -> Option<u8> {
        self.features.lock().unwrap().get(&id).copied()
    }

    /// Decode a G-key notification into the pressed-key bitmask (bit 0 = G1).
    pub fn gkey_mask(&self, report: &[u8]) -> Option<u16> {
        let idx = self.feature_index(feature::GKEYS)?;
        if report.len() >= 6 && report[1] == self.index && report[2] == idx && report[3] & 0x0f == 0 {
            Some(u16::from_le_bytes([report[4], report[5]]))
        } else {
            None
        }
    }

    // --------------------------------------------------------- disable keys

    /// Disable exactly `usages` (HID keyboard usages); everything else is
    /// re-enabled. Volatile: the keyboard forgets it on power cycle.
    pub fn set_disabled_keys(&self, usages: &[u8]) -> Result<()> {
        self.feature_call(feature::DISABLE_KEYS_BY_USAGE, 3, &[])?;
        for chunk in usages.chunks(16) {
            self.feature_call(feature::DISABLE_KEYS_BY_USAGE, 1, chunk)?;
        }
        Ok(())
    }

    // -------------------------------------------------------------- lighting

    fn read_color_led_zones(&self) -> Result<Vec<LedZone>> {
        let info = self.feature_call(feature::COLOR_LED_EFFECTS, 0, &[])?;
        let count = info[0].min(8);
        let mut zones = Vec::new();
        for z in 0..count {
            let zr = self.feature_call(feature::COLOR_LED_EFFECTS, 1, &[z, 0xff, 0])?;
            let mut zone = LedZone { index: z, location: u16::from_be_bytes([zr[1], zr[2]]), effects: Vec::new() };
            for e in 0..zr[3].min(32) {
                let er = self.feature_call(feature::COLOR_LED_EFFECTS, 2, &[z, e, 0])?;
                zone.effects.push(Effect {
                    index: er[1],
                    id: u16::from_be_bytes([er[2], er[3]]),
                    period: u16::from_be_bytes([er[6], er[7]]),
                });
            }
            zones.push(zone);
        }
        Ok(zones)
    }

    fn read_rgb_clusters(&self) -> Result<Vec<LedZone>> {
        let info = self.feature_call(feature::RGB_EFFECTS, 0, &[0xff, 0xff, 0])?;
        let count = info[2].min(16);
        let mut zones = Vec::new();
        for c in 0..count {
            let Ok(cr) = self.feature_call(feature::RGB_EFFECTS, 0, &[c, 0xff, 0]) else { continue };
            let mut zone = LedZone { index: c, location: u16::from_be_bytes([cr[2], cr[3]]), effects: Vec::new() };
            for e in 0..cr[4].min(32) {
                let Ok(er) = self.feature_call(feature::RGB_EFFECTS, 0, &[c, e, 0]) else { continue };
                zone.effects.push(Effect {
                    index: e,
                    id: u16::from_be_bytes([er[2], er[3]]),
                    period: u16::from_be_bytes([er[6], er[7]]),
                });
            }
            if !zone.effects.is_empty() {
                zones.push(zone);
            }
        }
        Ok(zones)
    }

    fn read_per_key_zones(&self) -> Result<Vec<u8>> {
        let mut zones = Vec::new();
        for page in 0u8..3 {
            let Ok(r) = self.feature_call(feature::PER_KEY_LIGHTING_V2, 0, &[0, page, 0]) else { continue };
            for byte in 0..14usize {
                let v = r.get(2 + byte).copied().unwrap_or(0);
                for bit in 0..8 {
                    if v & (1 << bit) != 0 {
                        let zone = page as usize * 112 + byte * 8 + bit;
                        if (1..=0xfe).contains(&zone) {
                            zones.push(zone as u8);
                        }
                    }
                }
            }
        }
        Ok(zones)
    }

    /// Take lighting control away from the onboard profile (keyboards).
    pub fn claim_rgb(&self) -> Result<()> {
        if self.has(feature::RGB_EFFECTS) {
            let params: &[u8] = if self.kind == DeviceKind::Mouse { &[1, 3, 4] } else { &[1, 1] };
            self.feature_call(feature::RGB_EFFECTS, 5, params)?;
        }
        Ok(())
    }

    /// Apply an effect to a 0x8070 zone (mouse LEDs).
    pub fn set_color_led(&self, zone: &LedZone, effect: &LightEffect) -> Result<()> {
        let (eff, mut params) = encode_effect(zone, effect)?;
        if matches!(effect, LightEffect::Static { .. }) {
            params[3] = 0;
        }
        let mut payload = vec![zone.index, eff];
        payload.extend_from_slice(&params);
        payload.push(0x01);
        self.feature_call(feature::COLOR_LED_EFFECTS, 3, &payload)?;
        Ok(())
    }

    /// Apply an effect to a 0x8071 cluster (keyboard / newer mice).
    pub fn set_rgb_cluster(&self, zone: &LedZone, effect: &LightEffect) -> Result<()> {
        let (eff, params) = encode_effect(zone, effect)?;
        let mut payload = vec![zone.index, eff];
        payload.extend_from_slice(&params);
        payload.extend_from_slice(&[0x01, 0, 0, 0]);
        self.feature_call(feature::RGB_EFFECTS, 1, &payload)?;
        Ok(())
    }

    /// Paint per-key lighting: every advertised key gets `base`, then
    /// `overrides` on top. One frame, committed at the end.
    pub fn set_per_key(&self, base: Rgb, overrides: &[(u8, Rgb)]) -> Result<()> {
        let mut by_color: Vec<(Rgb, Vec<u8>)> = Vec::new();
        let custom: HashMap<u8, Rgb> = overrides.iter().copied().collect();
        for &zone in &self.caps.per_key_zones {
            let color = custom.get(&zone).copied().unwrap_or(base);
            match by_color.iter_mut().find(|(c, _)| *c == color) {
                Some((_, zones)) => zones.push(zone),
                None => by_color.push((color, vec![zone])),
            }
        }
        for (color, zones) in by_color {
            for chunk in zones.chunks(13) {
                let mut p = vec![color.r, color.g, color.b];
                p.extend_from_slice(chunk);
                self.feature_call(feature::PER_KEY_LIGHTING_V2, 6, &p)?;
            }
        }
        self.feature_call(feature::PER_KEY_LIGHTING_V2, 7, &[0, 0, 0, 0, 0])?;
        Ok(())
    }
}

fn encode_effect(zone: &LedZone, effect: &LightEffect) -> Result<(u8, [u8; 10])> {
    let found = effect
        .effect_ids()
        .iter()
        .find_map(|id| zone.effects.iter().find(|e| e.id == *id))
        .ok_or_else(|| HidppError::Other(format!("la zona {} no admite el efecto {}", zone.name(), effect.label())))?;
    let mut p = [0u8; 10];
    match *effect {
        LightEffect::Off => {}
        LightEffect::Static { color } => {
            p[0] = color.r;
            p[1] = color.g;
            p[2] = color.b;
            p[3] = 0x02;
        }
        LightEffect::Breathing { color, period_ms, intensity } => {
            p[0] = color.r;
            p[1] = color.g;
            p[2] = color.b;
            p[3..5].copy_from_slice(&period_ms.to_be_bytes());
            p[6] = intensity;
        }
        LightEffect::Cycle { period_ms, intensity } => {
            p[5..7].copy_from_slice(&period_ms.to_be_bytes());
            p[7] = intensity;
        }
        // Wave: speed is split around the direction byte (lo at p6, hi at
        // p9), as OpenRGB's G815/G915 controller does; p8 is brightness.
        LightEffect::Wave { period_ms, direction } => {
            let [hi, lo] = period_ms.to_be_bytes();
            p[6] = lo;
            p[7] = direction;
            p[8] = 100;
            p[9] = hi;
        }
    }
    Ok((found.index, p))
}

/// Logitech's 1S Li-ion discharge curve (Solaar's table).
pub fn voltage_to_percent(mv: u16) -> u8 {
    const TABLE: [(u16, u8); 13] = [
        (4186, 100), (4067, 90), (3989, 80), (3922, 70), (3859, 60), (3811, 50),
        (3778, 40), (3751, 30), (3717, 20), (3671, 10), (3646, 5), (3579, 2), (3500, 0),
    ];
    if mv >= TABLE[0].0 {
        return 100;
    }
    for w in TABLE.windows(2) {
        let (hv, hp) = w[0];
        let (lv, lp) = w[1];
        if mv >= lv {
            let span = (hv - lv) as f32;
            return (lp as f32 + (mv - lv) as f32 / span * (hp - lp) as f32).round() as u8;
        }
    }
    0
}
