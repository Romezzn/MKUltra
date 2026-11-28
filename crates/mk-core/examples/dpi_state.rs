// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Read-only: why is the mouse at this DPI? Prints mode, current profile,
//! current DPI index and the head of the flash and ROM profiles.
use mk_core::{discovery, hidpp::DeviceKind, transport::swid, HidApi};
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}
fn main() {
    let api = HidApi::new().unwrap();
    let dev = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == DeviceKind::Mouse).expect("mouse");
    let st = dev.read_status();
    println!("status: dpi={:?} mode={:?}", st.dpi, st.onboard_mode);
    let f = 0x8100;
    for (name, func) in [("get mode (fn2)", 2u8), ("get current profile (fn4)", 4), ("get current dpi index (fn12)", 12)] {
        match dev.feature_call(f, func, &[]) {
            Ok(r) => println!("{name}: {}", hex(&r[..6.min(r.len())])),
            Err(e) => println!("{name}: error {e}"),
        }
    }
    let size = dev.onboard_info().unwrap().sector_size as usize;
    for sector in [0x0001u16, 0x0101, 0x0102] {
        match dev.read_sector(sector, size) {
            Ok(raw) => println!("sector {sector:#06x}: {}", hex(&raw[..16])),
            Err(e) => println!("sector {sector:#06x}: error {e}"),
        }
    }
}
