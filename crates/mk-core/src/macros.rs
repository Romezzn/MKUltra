// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Software macros for G-keys, executed by the user-session agent.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Step {
    /// Press and release a key chord (HID usage + modifier bits).
    Tap { modifiers: u8, key: u8 },
    /// Hold a key chord down / release it (for drags, push-to-talk...).
    Down { modifiers: u8, key: u8 },
    Up { modifiers: u8, key: u8 },
    /// Type text as Unicode, independent of keyboard layout.
    Text { text: String },
    /// Media / consumer usage.
    Media { usage: u16 },
    Delay { ms: u32 },
    /// Start a program / open a file or URL.
    Launch { target: String },
}

impl Step {
    pub fn label(&self) -> String {
        match self {
            Step::Tap { modifiers, key } => format!("Pulsar {}", crate::keys::chord_label(*modifiers, *key)),
            Step::Down { modifiers, key } => format!("Mantener {}", crate::keys::chord_label(*modifiers, *key)),
            Step::Up { modifiers, key } => format!("Soltar {}", crate::keys::chord_label(*modifiers, *key)),
            Step::Text { text } => format!("Escribir «{text}»"),
            Step::Media { usage } => crate::keys::consumer_label(*usage).to_string(),
            Step::Delay { ms } => format!("Esperar {ms} ms"),
            Step::Launch { target } => format!("Abrir {target}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Macro {
    #[serde(default)]
    pub name: String,
    pub steps: Vec<Step>,
}

/// Key into `DeviceConfig::macros`: bank (M1..M3, as onboard sector 1..3) and G-key (1-based).
pub fn macro_key(bank: u16, gkey: u8) -> String {
    format!("M{bank}:G{gkey}")
}
