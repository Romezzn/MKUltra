// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Read-only: hex dump a sector. usage: sector <keyboard|mouse> <sector>
use mk_core::{discovery, hidpp::DeviceKind, transport::swid, HidApi};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let kind = if a[1] == "keyboard" { DeviceKind::Keyboard } else { DeviceKind::Mouse };
    let sector: u16 = a[2].parse().unwrap();
    let api = HidApi::new().unwrap();
    let dev = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == kind).unwrap();
    let size = dev.onboard_info().unwrap().sector_size as usize;
    let raw = dev.read_sector(sector, size).unwrap();
    for (i, c) in raw.chunks(16).enumerate() { println!("{:03x}: {}", i * 16, c.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")); }
}
