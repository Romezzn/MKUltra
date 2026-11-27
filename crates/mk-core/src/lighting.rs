// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Effect ids and parameter layouts follow the OpenMouse drivers
// (AGPL-3.0-or-later). See NOTICE.md.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim_start_matches('#');
        if s.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Self::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode")]
pub enum LightEffect {
    Off,
    Static { color: Rgb },
    Breathing { color: Rgb, period_ms: u16, intensity: u8 },
    Cycle { period_ms: u16, intensity: u8 },
    Wave {
        period_ms: u16,
        /// 0x8071 wave direction / shape, see `WAVE_DIRECTIONS`.
        #[serde(default = "default_wave_direction")]
        direction: u8,
    },
}

fn default_wave_direction() -> u8 {
    1
}

/// Wave directions/shapes understood by Logitech keyboards (0x8071 wave).
pub const WAVE_DIRECTIONS: [(u8, &str); 6] = [
    (1, "→ Izq. a der."),
    (6, "← Der. a izq."),
    (2, "↓ Arriba a abajo"),
    (7, "↑ Abajo a arriba"),
    (3, "◎ Centro a bordes"),
    (8, "◉ Bordes a centro"),
];

impl Default for LightEffect {
    fn default() -> Self {
        LightEffect::Static { color: Rgb::new(0, 229, 255) }
    }
}

impl LightEffect {
    /// HID++ 0x8070/0x8071 effect ids that implement this effect.
    pub fn effect_ids(&self) -> &'static [u16] {
        match self {
            LightEffect::Off => &[0x00],
            LightEffect::Static { .. } => &[0x01],
            LightEffect::Breathing { .. } => &[0x0a],
            LightEffect::Cycle { .. } => &[0x03, 0x15],
            LightEffect::Wave { .. } => &[0x04, 0x16],
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            LightEffect::Off => "Apagado",
            LightEffect::Static { .. } => "Fijo",
            LightEffect::Breathing { .. } => "Respiración",
            LightEffect::Cycle { .. } => "Ciclo de color",
            LightEffect::Wave { .. } => "Onda",
        }
    }

    pub fn color(&self) -> Option<Rgb> {
        match self {
            LightEffect::Static { color } | LightEffect::Breathing { color, .. } => Some(*color),
            _ => None,
        }
    }

    pub fn period(&self) -> Option<u16> {
        match self {
            LightEffect::Breathing { period_ms, .. } | LightEffect::Cycle { period_ms, .. } | LightEffect::Wave { period_ms, .. } => {
                Some(*period_ms)
            }
            _ => None,
        }
    }

    /// All variants with default parameters, for pickers.
    pub fn catalogue(color: Rgb, period_ms: u16) -> [LightEffect; 5] {
        [
            LightEffect::Off,
            LightEffect::Static { color },
            LightEffect::Breathing { color, period_ms, intensity: 100 },
            LightEffect::Cycle { period_ms, intensity: 100 },
            LightEffect::Wave { period_ms, direction: 1 },
        ]
    }
}
