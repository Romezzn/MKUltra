// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Read-only: print HID hot-plug events for N seconds (default 3).
fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(3);
    let (tx, rx) = std::sync::mpsc::channel();
    let w = mk_core::hotplug::watch(tx);
    println!("registered: {}", w.is_some());
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
        if let Ok(c) = rx.recv_timeout(left) {
            println!("{c:?}");
        }
    }
}
