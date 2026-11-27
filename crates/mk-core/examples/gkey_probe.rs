// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Enable G-key software control briefly, print any notifications, then restore.
use std::time::{Duration, Instant};
use mk_core::{discovery, hidpp::DeviceKind, transport::swid, HidApi};
fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(2);
    let api = HidApi::new().unwrap();
    let kb = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == DeviceKind::Keyboard).unwrap();
    println!("enable: {:?}", kb.set_gkey_software(true));
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Some(n) = kb.transport.wait_notification(Duration::from_millis(200)) {
            println!("notif {:02x?} gkeys={:?}", &n[..n.len().min(8)], kb.gkey_mask(&n));
        }
    }
    println!("disable: {:?}", kb.set_gkey_software(false));
}
