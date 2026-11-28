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

/// The G502's real damaged directory (CRC 0000, zeros from 0x90): rebuilt
/// with the same entries and a valid CRC.
#[test]
fn damaged_directory_is_rebuilt_with_same_entries() {
    use mk_core::onboard::{apply_crc, crc16, parse_directory, rebuild_directory};
    let mut old = vec![0xffu8; 255];
    let head = [0x00, 0x01, 0x01, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00];
    old[..head.len()].copy_from_slice(&head);
    for b in &mut old[0x90..] {
        *b = 0;
    }
    let stored = u16::from_be_bytes([old[253], old[254]]);
    assert_ne!(crc16(&old), stored, "fixture must fail its CRC");

    let new = rebuild_directory(&old, 5).expect("rebuilt");
    assert_eq!(new.len(), 255);
    assert_eq!(&new[..20], &old[..20], "entries kept byte for byte");
    assert!(new[20..253].iter().all(|b| *b == 0xff));
    let mut check = new.clone();
    apply_crc(&mut check);
    assert_eq!(check, new, "CRC valid");
    assert_eq!(parse_directory(&new), parse_directory(&old));
    // Nothing plausible to keep: refuse.
    assert!(rebuild_directory(&vec![0xffu8; 255], 5).is_none());
}
