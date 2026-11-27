// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Offline checks against the backups taken from the real devices.
use mk_core::onboard::{crc16, Binding, OnboardSnapshot, ProfileV1};

fn snapshots() -> Vec<OnboardSnapshot> {
    let dir = mk_core::config::data_dir().join("backups");
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten().filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()).collect()
}

#[test]
fn unedited_profiles_encode_identically() {
    for snap in snapshots() {
        for p in &snap.profiles {
            assert_eq!(p.encode(), p.raw, "sector {} changed without edits", p.sector);
        }
    }
}

#[test]
fn edit_touches_only_that_record_and_crc() {
    for snap in snapshots() {
        for p in &snap.profiles {
            let mut e: ProfileV1 = p.clone();
            e.buttons[0] = Binding::Key { modifiers: 0x01, key: 0x06 };
            let out = e.encode();
            let n = out.len();
            assert_eq!(crc16(&out), u16::from_be_bytes([out[n - 2], out[n - 1]]));
            let diff: Vec<usize> = (0..n).filter(|i| out[*i] != p.raw[*i]).collect();
            assert!(diff.iter().all(|i| (0x20..0x24).contains(i) || *i >= n - 2), "unexpected bytes changed: {diff:?}");
            let back = ProfileV1::decode(p.sector, p.enabled, out, p.buttons.len() as u8);
            assert_eq!(back.buttons[0], Binding::Key { modifiers: 0x01, key: 0x06 });
        }
    }
}
