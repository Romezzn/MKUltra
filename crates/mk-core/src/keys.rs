// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! HID usage names for key pickers and labels.

/// (usage, label) for the keyboard page, in picker order.
pub const KEYS: &[(u8, &str)] = &[
    (0x04, "A"), (0x05, "B"), (0x06, "C"), (0x07, "D"), (0x08, "E"), (0x09, "F"), (0x0a, "G"), (0x0b, "H"),
    (0x0c, "I"), (0x0d, "J"), (0x0e, "K"), (0x0f, "L"), (0x10, "M"), (0x11, "N"), (0x12, "O"), (0x13, "P"),
    (0x14, "Q"), (0x15, "R"), (0x16, "S"), (0x17, "T"), (0x18, "U"), (0x19, "V"), (0x1a, "W"), (0x1b, "X"),
    (0x1c, "Y"), (0x1d, "Z"),
    (0x1e, "1"), (0x1f, "2"), (0x20, "3"), (0x21, "4"), (0x22, "5"), (0x23, "6"), (0x24, "7"), (0x25, "8"),
    (0x26, "9"), (0x27, "0"),
    (0x28, "Enter"), (0x29, "Esc"), (0x2a, "Retroceso"), (0x2b, "Tab"), (0x2c, "Espacio"), (0x2d, "'"),
    (0x2e, "¡"), (0x2f, "`"), (0x30, "+"), (0x32, "Ç"), (0x33, "Ñ"), (0x34, "´"), (0x35, "º"), (0x36, ","),
    (0x37, "."), (0x38, "-"), (0x39, "Bloq Mayús"),
    (0x3a, "F1"), (0x3b, "F2"), (0x3c, "F3"), (0x3d, "F4"), (0x3e, "F5"), (0x3f, "F6"), (0x40, "F7"),
    (0x41, "F8"), (0x42, "F9"), (0x43, "F10"), (0x44, "F11"), (0x45, "F12"),
    (0x46, "Impr Pant"), (0x47, "Bloq Despl"), (0x48, "Pausa"), (0x49, "Insert"), (0x4a, "Inicio"),
    (0x4b, "RePág"), (0x4c, "Supr"), (0x4d, "Fin"), (0x4e, "AvPág"), (0x4f, "→"), (0x50, "←"), (0x51, "↓"),
    (0x52, "↑"), (0x53, "Bloq Num"), (0x54, "Num /"), (0x55, "Num *"), (0x56, "Num -"), (0x57, "Num +"),
    (0x58, "Num Enter"), (0x59, "Num 1"), (0x5a, "Num 2"), (0x5b, "Num 3"), (0x5c, "Num 4"), (0x5d, "Num 5"),
    (0x5e, "Num 6"), (0x5f, "Num 7"), (0x60, "Num 8"), (0x61, "Num 9"), (0x62, "Num 0"), (0x63, "Num ."),
    (0x64, "<"), (0x65, "Menú"),
    (0x68, "F13"), (0x69, "F14"), (0x6a, "F15"), (0x6b, "F16"), (0x6c, "F17"), (0x6d, "F18"), (0x6e, "F19"),
    (0x6f, "F20"), (0x70, "F21"), (0x71, "F22"), (0x72, "F23"), (0x73, "F24"),
];

pub const CONSUMER: &[(u16, &str)] = &[
    (0x00cd, "Reproducir / Pausa"),
    (0x00b5, "Pista siguiente"),
    (0x00b6, "Pista anterior"),
    (0x00b7, "Detener"),
    (0x00e2, "Silenciar"),
    (0x00e9, "Subir volumen"),
    (0x00ea, "Bajar volumen"),
    (0x0192, "Calculadora"),
    (0x0194, "Explorador"),
    (0x0223, "Navegador: inicio"),
    (0x0224, "Navegador: atrás"),
    (0x0225, "Navegador: adelante"),
];

/// Modifier bits in a HID boot report.
pub const MODIFIERS: &[(u8, &str)] = &[(0x01, "Ctrl"), (0x02, "Mayús"), (0x04, "Alt"), (0x08, "Win"), (0x40, "AltGr")];

pub fn key_label(usage: u8) -> String {
    KEYS.iter().find(|(u, _)| *u == usage).map(|(_, l)| l.to_string()).unwrap_or_else(|| format!("0x{usage:02X}"))
}

pub fn chord_label(modifiers: u8, key: u8) -> String {
    let mut parts: Vec<String> = MODIFIERS.iter().filter(|(b, _)| modifiers & b != 0).map(|(_, l)| l.to_string()).collect();
    if key != 0 {
        parts.push(key_label(key));
    }
    if parts.is_empty() {
        "(vacío)".into()
    } else {
        parts.join(" + ")
    }
}

pub fn consumer_label(usage: u16) -> &'static str {
    CONSUMER.iter().find(|(u, _)| *u == usage).map(|(_, l)| *l).unwrap_or("Multimedia")
}
