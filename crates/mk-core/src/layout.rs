// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Physical key layouts for the per-key lighting editor.
//!
//! Logitech's 0x8081 zone ids follow HID keyboard usages: a key's zone is its
//! usage minus 3, modifiers (0xE0..0xE7) map to 0x68..0x6F. G-keys, media keys
//! and the logo sit in vendor zones above that.

#[derive(Debug, Clone, Copy)]
pub struct Key {
    pub label: &'static str,
    pub zone: u8,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

const fn usage(u: u8) -> u8 {
    if u >= 0xe0 {
        u - 0x78
    } else {
        u - 3
    }
}

macro_rules! row {
    ($out:ident, $y:expr, $x0:expr; $( $label:literal $u:literal $w:literal ),* $(,)?) => {{
        let mut x = $x0;
        $(
            $out.push(Key { label: $label, zone: usage($u), x, y: $y, w: $w, h: 1.0 });
            x += $w;
        )*
        let _ = x;
    }};
}

/// Logitech G815, ISO Spanish layout.
pub fn g815_iso_es() -> Vec<Key> {
    let mut k = Vec::with_capacity(130);
    let m = 1.5; // main block offset (G-key column on the left)

    // G-keys column
    for (i, zone) in (0xb4u8..=0xb8).enumerate() {
        const NAMES: [&str; 5] = ["G1", "G2", "G3", "G4", "G5"];
        k.push(Key { label: NAMES[i], zone, x: 0.0, y: 1.25 + i as f32, w: 1.0, h: 1.0 });
    }

    // Function row
    k.push(Key { label: "Esc", zone: usage(0x29), x: m, y: 0.0, w: 1.0, h: 1.0 });
    let fkeys = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
    for (i, label) in fkeys.iter().enumerate() {
        let group = (i / 4) as f32;
        let x = m + 2.0 + i as f32 + group * 0.5;
        k.push(Key { label, zone: usage(0x3a + i as u8), x, y: 0.0, w: 1.0, h: 1.0 });
    }
    let nav = m + 15.25;
    for (i, (label, u)) in [("Impr", 0x46u8), ("Bloq", 0x47), ("Pausa", 0x48)].iter().enumerate() {
        k.push(Key { label, zone: usage(*u), x: nav + i as f32, y: 0.0, w: 1.0, h: 1.0 });
    }
    // Media keys and indicators above the numpad
    let pad = m + 18.5;
    for (i, (label, zone)) in [("⏮", 155u8), ("⏯", 156), ("⏭", 157), ("🔇", 158)].iter().enumerate() {
        k.push(Key { label, zone: *zone, x: pad + i as f32, y: 0.0, w: 1.0, h: 0.75 });
    }
    k.push(Key { label: "☀", zone: 153, x: nav - 1.25, y: -1.0, w: 1.0, h: 0.75 });
    k.push(Key { label: "LOGO", zone: 210, x: m, y: -1.0, w: 2.0, h: 0.75 });

    let y1 = 1.25;
    row!(k, y1, m; "º" 0x35 1.0, "1" 0x1e 1.0, "2" 0x1f 1.0, "3" 0x20 1.0, "4" 0x21 1.0, "5" 0x22 1.0, "6" 0x23 1.0,
        "7" 0x24 1.0, "8" 0x25 1.0, "9" 0x26 1.0, "0" 0x27 1.0, "'" 0x2d 1.0, "¡" 0x2e 1.0, "⌫" 0x2a 2.0);
    row!(k, y1 + 1.0, m; "Tab" 0x2b 1.5, "Q" 0x14 1.0, "W" 0x1a 1.0, "E" 0x08 1.0, "R" 0x15 1.0, "T" 0x17 1.0, "Y" 0x1c 1.0,
        "U" 0x18 1.0, "I" 0x0c 1.0, "O" 0x12 1.0, "P" 0x13 1.0, "`" 0x2f 1.0, "+" 0x30 1.0);
    k.push(Key { label: "⏎", zone: usage(0x28), x: m + 13.75, y: y1 + 1.0, w: 1.25, h: 2.0 });
    row!(k, y1 + 2.0, m; "Bloq May" 0x39 1.75, "A" 0x04 1.0, "S" 0x16 1.0, "D" 0x07 1.0, "F" 0x09 1.0, "G" 0x0a 1.0, "H" 0x0b 1.0,
        "J" 0x0d 1.0, "K" 0x0e 1.0, "L" 0x0f 1.0, "Ñ" 0x33 1.0, "´" 0x34 1.0, "Ç" 0x32 1.0);
    row!(k, y1 + 3.0, m; "⇧" 0xe1 1.25, "<" 0x64 1.0, "Z" 0x1d 1.0, "X" 0x1b 1.0, "C" 0x06 1.0, "V" 0x19 1.0, "B" 0x05 1.0,
        "N" 0x11 1.0, "M" 0x10 1.0, "," 0x36 1.0, "." 0x37 1.0, "-" 0x38 1.0, "⇧" 0xe5 2.75);
    row!(k, y1 + 4.0, m; "Ctrl" 0xe0 1.25, "Win" 0xe3 1.25, "Alt" 0xe2 1.25, "" 0x2c 6.25, "AltGr" 0xe6 1.25, "Win" 0xe7 1.25,
        "Menú" 0x65 1.25, "Ctrl" 0xe4 1.25);

    // Navigation cluster
    row!(k, y1, nav; "Ins" 0x49 1.0, "Inicio" 0x4a 1.0, "RePág" 0x4b 1.0);
    row!(k, y1 + 1.0, nav; "Supr" 0x4c 1.0, "Fin" 0x4d 1.0, "AvPág" 0x4e 1.0);
    k.push(Key { label: "↑", zone: usage(0x52), x: nav + 1.0, y: y1 + 3.0, w: 1.0, h: 1.0 });
    row!(k, y1 + 4.0, nav; "←" 0x50 1.0, "↓" 0x51 1.0, "→" 0x4f 1.0);

    // Numpad
    row!(k, y1, pad; "Num" 0x53 1.0, "/" 0x54 1.0, "*" 0x55 1.0, "-" 0x56 1.0);
    row!(k, y1 + 1.0, pad; "7" 0x5f 1.0, "8" 0x60 1.0, "9" 0x61 1.0);
    k.push(Key { label: "+", zone: usage(0x57), x: pad + 3.0, y: y1 + 1.0, w: 1.0, h: 2.0 });
    row!(k, y1 + 2.0, pad; "4" 0x5c 1.0, "5" 0x5d 1.0, "6" 0x5e 1.0);
    row!(k, y1 + 3.0, pad; "1" 0x59 1.0, "2" 0x5a 1.0, "3" 0x5b 1.0);
    k.push(Key { label: "⏎", zone: usage(0x58), x: pad + 3.0, y: y1 + 3.0, w: 1.0, h: 2.0 });
    row!(k, y1 + 4.0, pad; "0" 0x62 2.0, "." 0x63 1.0);

    // Shift everything down so the logo row starts at y = 0
    for key in &mut k {
        key.y += 1.0;
    }
    k
}

/// Pick a layout for a device name, if we have one.
pub fn layout_for(name: &str) -> Option<Vec<Key>> {
    let upper = name.to_uppercase();
    if upper.contains("G815") || upper.contains("G915") {
        Some(g815_iso_es())
    } else {
        None
    }
}
