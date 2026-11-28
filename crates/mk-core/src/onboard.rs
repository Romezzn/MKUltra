// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Profile layout, CRC, button records and directory format ported from
// OpenMouse (github.com/OpenMouse-Project/mouse-protocol, AGPL-3.0-or-later). See NOTICE.md.

//! HID++ 0x8100 onboard profiles: flash sectors that the device runs from in
//! onboard mode. Format "v1" (profile formats 1-5, G502 / G403 / G703 era) is
//! decoded and editable; anything else is exposed read-only as raw bytes.
//!
//! Layout and CRC follow libratbag's hidpp20 profile code and the OpenMouse
//! onboard-profile decoder (vendor/mouse-protocol).

use serde::{Deserialize, Serialize};

use crate::error::{HidppError, Result};
use crate::hidpp::{feature, LogiDevice};
use crate::lighting::{LightEffect, Rgb};

const FN_INFO: u8 = 0;
const FN_SET_CURRENT: u8 = 3;
const FN_GET_CURRENT: u8 = 4;
const FN_MEM_READ: u8 = 5;
const FN_MEM_ADDR_WRITE: u8 = 6;
const FN_MEM_WRITE: u8 = 7;
const FN_MEM_WRITE_END: u8 = 8;

/// Formats whose v1 sector layout has been written successfully by OpenMouse
/// on real hardware (their WRITABLE_FORMATS) and that this decoder handles.
const WRITABLE_V1: [u8; 3] = [2, 3, 4];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardInfo {
    pub memory_model: u8,
    pub format: u8,
    pub macro_format: u8,
    pub profile_count: u8,
    pub button_count: u8,
    pub sector_count: u8,
    pub sector_size: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry {
    pub sector: u16,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Special {
    TiltLeft = 1,
    TiltRight = 2,
    NextDpi = 3,
    PrevDpi = 4,
    CycleDpi = 5,
    DefaultDpi = 6,
    DpiShift = 7,
    NextProfile = 8,
    PrevProfile = 9,
    CycleProfile = 10,
    GShift = 11,
    Battery = 12,
}

impl Special {
    pub const ALL: [Special; 12] = [
        Special::TiltLeft,
        Special::TiltRight,
        Special::NextDpi,
        Special::PrevDpi,
        Special::CycleDpi,
        Special::DefaultDpi,
        Special::DpiShift,
        Special::NextProfile,
        Special::PrevProfile,
        Special::CycleProfile,
        Special::GShift,
        Special::Battery,
    ];
    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| *s as u8 == v)
    }
    pub fn label(&self) -> &'static str {
        match self {
            Special::TiltLeft => "Inclinar rueda ←",
            Special::TiltRight => "Inclinar rueda →",
            Special::NextDpi => "DPI siguiente",
            Special::PrevDpi => "DPI anterior",
            Special::CycleDpi => "Ciclo DPI",
            Special::DefaultDpi => "DPI por defecto",
            Special::DpiShift => "DPI Shift (sniper)",
            Special::NextProfile => "Perfil siguiente",
            Special::PrevProfile => "Perfil anterior",
            Special::CycleProfile => "Ciclo de perfiles",
            Special::GShift => "G-Shift",
            Special::Battery => "Indicador de batería",
        }
    }
}

/// What one button does, as stored in a 4-byte profile record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Binding {
    Disabled,
    /// Mouse button bitmask (1 left, 2 right, 4 middle, 8 back, 16 forward).
    Mouse(u16),
    /// HID keyboard usage plus modifier bitmask (1 LCtrl, 2 LShift, 4 LAlt, 8 LWin...).
    Key { modifiers: u8, key: u8 },
    /// HID consumer usage (media keys).
    Consumer(u16),
    Special(Special),
    /// Switch to onboard profile N (keyboards: M1/M2/M3).
    Profile(u8),
    /// Anything we don't decode (macros, vendor records) is kept verbatim.
    Raw([u8; 4]),
}

impl Binding {
    pub fn decode(b: &[u8]) -> Self {
        let r = [b[0], b[1], b[2], b[3]];
        match r {
            [0xff, 0xff, 0xff, 0xff] => Binding::Disabled,
            [0x80, 0x01, hi, lo] => Binding::Mouse(u16::from_be_bytes([hi, lo])),
            [0x80, 0x02, m, k] => Binding::Key { modifiers: m, key: k },
            [0x80, 0x03, hi, lo] => Binding::Consumer(u16::from_be_bytes([hi, lo])),
            [0x90, 0x0d, 0xff, n] => Binding::Profile(n),
            [0x90, code, 0, 0] => Special::from_u8(code).map(Binding::Special).unwrap_or(Binding::Raw(r)),
            _ => Binding::Raw(r),
        }
    }
    pub fn encode(&self) -> [u8; 4] {
        match *self {
            Binding::Disabled => [0xff; 4],
            Binding::Mouse(mask) => {
                let [hi, lo] = mask.to_be_bytes();
                [0x80, 0x01, hi, lo]
            }
            Binding::Key { modifiers, key } => [0x80, 0x02, modifiers, key],
            Binding::Consumer(u) => {
                let [hi, lo] = u.to_be_bytes();
                [0x80, 0x03, hi, lo]
            }
            Binding::Special(s) => [0x90, s as u8, 0, 0],
            Binding::Profile(n) => [0x90, 0x0d, 0xff, n],
            Binding::Raw(r) => r,
        }
    }
    pub fn label(&self) -> String {
        match *self {
            Binding::Disabled => "Desactivado".into(),
            Binding::Mouse(1) => "Clic izquierdo".into(),
            Binding::Mouse(2) => "Clic derecho".into(),
            Binding::Mouse(4) => "Clic central".into(),
            Binding::Mouse(8) => "Atrás".into(),
            Binding::Mouse(16) => "Adelante".into(),
            Binding::Mouse(m) => format!("Botones 0x{m:02x}"),
            Binding::Key { modifiers, key } => crate::keys::chord_label(modifiers, key),
            Binding::Consumer(u) => crate::keys::consumer_label(u).to_string(),
            Binding::Special(s) => s.label().into(),
            Binding::Profile(n) => format!("Perfil interno {n}"),
            Binding::Raw([0x00, ..]) => "Macro".into(),
            Binding::Raw(r) => format!("{:02X} {:02X} {:02X} {:02X}", r[0], r[1], r[2], r[3]),
        }
    }
}

/// A decoded v1 profile. `raw` keeps every byte so unknown fields survive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileV1 {
    pub sector: u16,
    pub enabled: bool,
    pub raw: Vec<u8>,
    pub crc_ok: bool,
    pub name: String,
    pub report_rate_hz: u16,
    pub default_dpi: u8,
    pub shift_dpi: u8,
    /// Five slots; 0 = unused.
    pub dpi: [u16; 5],
    pub angle_snapping: bool,
    pub buttons: Vec<Binding>,
    pub gshift: Vec<Binding>,
    /// Two LED zones (primary, logo) while active.
    pub leds: [LedRecord; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedRecord(pub [u8; 11]);

impl LedRecord {
    pub fn effect(&self) -> Option<LightEffect> {
        let b = self.0;
        let color = Rgb::new(b[1], b[2], b[3]);
        match b[0] {
            0x00 => Some(LightEffect::Off),
            0x01 => Some(LightEffect::Static { color }),
            0x03 => Some(LightEffect::Cycle { period_ms: u16::from_be_bytes([b[6], b[7]]), intensity: if b[8] == 0 { 100 } else { b[8] } }),
            0x0a => Some(LightEffect::Breathing { color, period_ms: u16::from_be_bytes([b[4], b[5]]), intensity: if b[7] == 0 { 100 } else { b[7] } }),
            _ => None,
        }
    }
    pub fn from_effect(e: &LightEffect) -> Self {
        let mut b = [0u8; 11];
        match *e {
            LightEffect::Off => {}
            LightEffect::Static { color } => {
                b[0] = 0x01;
                b[1..4].copy_from_slice(&[color.r, color.g, color.b]);
            }
            LightEffect::Breathing { color, period_ms, intensity } => {
                b[0] = 0x0a;
                b[1..4].copy_from_slice(&[color.r, color.g, color.b]);
                b[4..6].copy_from_slice(&period_ms.to_be_bytes());
                b[7] = intensity;
            }
            LightEffect::Cycle { period_ms, intensity } => {
                b[0] = 0x03;
                b[6..8].copy_from_slice(&period_ms.to_be_bytes());
                b[8] = intensity;
            }
            LightEffect::Wave { period_ms, .. } => {
                b[0] = 0x03;
                b[6..8].copy_from_slice(&period_ms.to_be_bytes());
                b[8] = 100;
            }
        }
        LedRecord(b)
    }
}

fn yes() -> bool {
    true
}

pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xffff;
    for &byte in &bytes[..bytes.len() - 2] {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

fn stored_crc(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[bytes.len() - 2], bytes[bytes.len() - 1]])
}

pub fn apply_crc(bytes: &mut [u8]) {
    let crc = crc16(bytes).to_be_bytes();
    let n = bytes.len();
    bytes[n - 2] = crc[0];
    bytes[n - 1] = crc[1];
}

/// A valid directory with the same entries as `old` (byte for byte), the
/// rest erased to 0xff and a fresh CRC. `None` if `old` has no plausible entries.
pub fn rebuild_directory(old: &[u8], profile_count: usize) -> Option<Vec<u8>> {
    let entries = parse_directory(old);
    if entries.is_empty() || entries.len() > profile_count.max(1) + 1 || old.len() < 4 * entries.len() + 2 {
        return None;
    }
    let mut new = vec![0xffu8; old.len()];
    let n = entries.len() * 4;
    new[..n].copy_from_slice(&old[..n]);
    apply_crc(&mut new);
    (parse_directory(&new) == entries).then_some(new)
}

pub fn parse_directory(bytes: &[u8]) -> Vec<DirEntry> {
    let mut out = Vec::new();
    for c in bytes.chunks_exact(4) {
        let sector = u16::from_be_bytes([c[0], c[1]]);
        if sector == 0xffff || sector == 0 {
            break;
        }
        out.push(DirEntry { sector, enabled: c[2] == 1 });
    }
    out
}

fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

impl ProfileV1 {
    pub fn decode(sector: u16, enabled: bool, raw: Vec<u8>, button_count: u8) -> Self {
        let crc_ok = raw.len() > 2 && crc16(&raw) == stored_crc(&raw);
        let rate_ms = raw[0x00];
        let mut dpi = [0u16; 5];
        for (i, slot) in dpi.iter_mut().enumerate() {
            let v = le16(&raw, 0x03 + i * 2);
            *slot = if v == 0xffff { 0 } else { v };
        }
        let n = (button_count as usize).clamp(1, 16);
        let buttons = (0..n).map(|i| Binding::decode(&raw[0x20 + i * 4..])).collect();
        let gshift = (0..n).map(|i| Binding::decode(&raw[0x60 + i * 4..])).collect();
        let name_bytes = &raw[0xa0..0xd0];
        let name = if name_bytes.iter().all(|b| *b == 0xff) {
            String::new()
        } else {
            let units: Vec<u16> = name_bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0 && *u != 0xffff).collect();
            String::from_utf16_lossy(&units).trim().to_string()
        };
        let mut leds = [LedRecord([0; 11]); 2];
        for (i, led) in leds.iter_mut().enumerate() {
            led.0.copy_from_slice(&raw[0xd0 + i * 11..0xd0 + i * 11 + 11]);
        }
        ProfileV1 {
            sector,
            enabled,
            crc_ok,
            name,
            report_rate_hz: if rate_ms == 0 || rate_ms == 0xff { 0 } else { (1000 / rate_ms as u16) as u16 },
            default_dpi: raw[0x01],
            shift_dpi: raw[0x02],
            dpi,
            angle_snapping: raw[0x11] == 1,
            buttons,
            gshift,
            leds,
            raw,
        }
    }

    /// Patch only the fields that differ from what `raw` decodes to, then fix
    /// the CRC. An unedited profile encodes to exactly its original bytes.
    pub fn encode(&self) -> Vec<u8> {
        let orig = ProfileV1::decode(self.sector, self.enabled, self.raw.clone(), self.buttons.len() as u8);
        let mut b = self.raw.clone();
        if self.report_rate_hz != orig.report_rate_hz && self.report_rate_hz > 0 {
            b[0x00] = (1000 / self.report_rate_hz).clamp(1, 8) as u8;
        }
        if self.default_dpi != orig.default_dpi {
            b[0x01] = self.default_dpi;
        }
        if self.shift_dpi != orig.shift_dpi {
            b[0x02] = self.shift_dpi;
        }
        for (i, v) in self.dpi.iter().enumerate() {
            if *v != orig.dpi[i] {
                b[0x03 + i * 2..0x05 + i * 2].copy_from_slice(&v.to_le_bytes());
            }
        }
        if self.angle_snapping != orig.angle_snapping {
            b[0x11] = self.angle_snapping as u8;
        }
        for (i, binding) in self.buttons.iter().enumerate() {
            if *binding != orig.buttons[i] {
                b[0x20 + i * 4..0x24 + i * 4].copy_from_slice(&binding.encode());
            }
        }
        for (i, binding) in self.gshift.iter().enumerate() {
            if *binding != orig.gshift[i] {
                b[0x60 + i * 4..0x64 + i * 4].copy_from_slice(&binding.encode());
            }
        }
        if self.name != orig.name {
            let mut name = [0u8; 0x30];
            for (i, u) in self.name.encode_utf16().take(0x30 / 2 - 1).enumerate() {
                name[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
            b[0xa0..0xd0].copy_from_slice(&name);
        }
        for (i, led) in self.leds.iter().enumerate() {
            if *led != orig.leds[i] {
                b[0xd0 + i * 11..0xd0 + i * 11 + 11].copy_from_slice(&led.0);
            }
        }
        if b != self.raw {
            apply_crc(&mut b);
        }
        b
    }

    pub fn dpi_slots(&self) -> usize {
        self.dpi.iter().filter(|d| **d != 0).count()
    }
}

/// Everything read from the device's onboard memory in one go.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardSnapshot {
    pub info: OnboardInfo,
    pub directory: Vec<DirEntry>,
    /// Sector 0 exactly as read (kept in backups).
    #[serde(default)]
    pub directory_raw: Vec<u8>,
    /// The directory passes its CRC. When it does not, the firmware ignores
    /// every stored profile and runs its built-in (ROM) one.
    #[serde(default = "yes")]
    pub directory_ok: bool,
    pub current: u16,
    pub writable: bool,
    pub profiles: Vec<ProfileV1>,
}

impl LogiDevice {
    pub fn onboard_info(&self) -> Result<OnboardInfo> {
        let r = self.feature_call(feature::ONBOARD_PROFILES, FN_INFO, &[])?;
        Ok(OnboardInfo {
            memory_model: r[0],
            format: r[1],
            macro_format: r[2],
            profile_count: r[3],
            button_count: r[5],
            sector_count: r[6],
            sector_size: u16::from_be_bytes([r[7], r[8]]),
        })
    }

    pub fn current_profile(&self) -> Result<u16> {
        let r = self.feature_call(feature::ONBOARD_PROFILES, FN_GET_CURRENT, &[])?;
        Ok(u16::from_be_bytes([r[0], r[1]]))
    }

    /// Volatile: switch which stored profile is running.
    pub fn set_current_profile(&self, sector: u16) -> Result<()> {
        let [hi, lo] = sector.to_be_bytes();
        self.feature_call(feature::ONBOARD_PROFILES, FN_SET_CURRENT, &[hi, lo])?;
        Ok(())
    }

    pub fn read_sector(&self, sector: u16, len: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len];
        let [shi, slo] = sector.to_be_bytes();
        let read = |offset: usize, buf: &mut Vec<u8>| -> Result<()> {
            let [ohi, olo] = (offset as u16).to_be_bytes();
            let r = self.feature_call(feature::ONBOARD_PROFILES, FN_MEM_READ, &[shi, slo, ohi, olo])?;
            let take = 16.min(len - offset);
            buf[offset..offset + take].copy_from_slice(&r[..take]);
            Ok(())
        };
        let mut offset = 0;
        while offset + 16 <= len {
            read(offset, &mut buf)?;
            offset += 16;
        }
        if offset < len && len >= 16 {
            read(len - 16, &mut buf)?;
        }
        Ok(buf)
    }

    /// WRITES FLASH. Writes one sector, reads it back and compares.
    pub fn write_sector(&self, sector: u16, bytes: &[u8]) -> Result<()> {
        let [shi, slo] = sector.to_be_bytes();
        let [lhi, llo] = (bytes.len() as u16).to_be_bytes();
        self.feature_call(feature::ONBOARD_PROFILES, FN_MEM_ADDR_WRITE, &[shi, slo, 0, 0, lhi, llo])?;
        for chunk in bytes.chunks(16) {
            let mut c = [0xffu8; 16];
            c[..chunk.len()].copy_from_slice(chunk);
            self.feature_call(feature::ONBOARD_PROFILES, FN_MEM_WRITE, &c)?;
        }
        self.feature_call(feature::ONBOARD_PROFILES, FN_MEM_WRITE_END, &[])?;
        let back = self.read_sector(sector, bytes.len())?;
        if back != bytes {
            return Err(HidppError::Other(format!("el sector {sector} no quedó como se escribió")));
        }
        Ok(())
    }

    pub fn read_onboard(&self) -> Result<OnboardSnapshot> {
        let info = self.onboard_info()?;
        let size = if (16..=1024).contains(&info.sector_size) { info.sector_size as usize } else { 255 };
        let directory_raw = self.read_sector(0, size)?;
        let directory = parse_directory(&directory_raw);
        let directory_ok = directory_raw.len() > 2 && crc16(&directory_raw) == stored_crc(&directory_raw);
        let current = self.current_profile().unwrap_or(0);
        let v1 = (1..=5).contains(&info.format);
        let mut profiles = Vec::new();
        if v1 {
            for entry in &directory {
                let raw = self.read_sector(entry.sector, size)?;
                profiles.push(ProfileV1::decode(entry.sector, entry.enabled, raw, info.button_count));
            }
        }
        let writable = v1 && WRITABLE_V1.contains(&info.format) && (size == 255 || size == 256);
        Ok(OnboardSnapshot { info, directory, directory_raw, directory_ok, current, writable, profiles })
    }

    /// WRITES FLASH. Rebuild a directory (sector 0) that fails its CRC: the
    /// same profile entries, byte for byte, the rest erased (0xff) as on a
    /// factory directory, and a fresh CRC. Read back and compared; on any
    /// mismatch the original sector is written back. Returns the original.
    pub fn repair_directory(&self) -> Result<Vec<u8>> {
        let info = self.onboard_info()?;
        let size = info.sector_size as usize;
        if !(size == 255 || size == 256) || !(1..=5).contains(&info.format) {
            return Err(HidppError::Other(format!("formato {} / sector {size}: reparación no soportada", info.format)));
        }
        let old = self.read_sector(0, size)?;
        if crc16(&old) == stored_crc(&old) {
            return Err(HidppError::Other("el directorio ya es válido".into()));
        }
        let new = rebuild_directory(&old, info.profile_count as usize)
            .ok_or_else(|| HidppError::Other("el directorio no tiene entradas reconocibles; no lo toco".into()))?;
        if let Err(e) = self.write_sector(0, &new) {
            let _ = self.write_sector(0, &old);
            return Err(e);
        }
        Ok(old)
    }

    /// WRITES FLASH. Persist one edited v1 profile. Refuses if the sector on
    /// the device changed since it was read or fails its own checksum; on a
    /// failed verify it restores the original bytes.
    pub fn write_profile(&self, edited: &ProfileV1) -> Result<()> {
        let original = self.read_sector(edited.sector, edited.raw.len())?;
        if original != edited.raw {
            return Err(HidppError::Other("el perfil cambió en el ratón desde que se leyó; vuelve a leerlo".into()));
        }
        if crc16(&original) != stored_crc(&original) {
            return Err(HidppError::Other("el perfil del ratón no pasa su checksum; no se escribe".into()));
        }
        let bytes = edited.encode();
        if bytes == original {
            return Ok(());
        }
        if let Err(e) = self.write_sector(edited.sector, &bytes) {
            let _ = self.write_sector(edited.sector, &original);
            return Err(e);
        }
        // Reload the running profile so the change takes effect now.
        if self.current_profile().ok() == Some(edited.sector) {
            let _ = self.set_current_profile(edited.sector);
        }
        Ok(())
    }
}
