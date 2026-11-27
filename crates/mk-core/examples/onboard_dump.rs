// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Read-only: dump onboard memory of every device and back it up to ProgramData.
use mk_core::{discovery, transport::swid, HidApi};
fn main() {
    let api = HidApi::new().unwrap();
    for dev in discovery::discover(&api, swid::CLI) {
        if !dev.caps.onboard_profiles { continue; }
        println!("== {} ", dev.name);
        match dev.read_onboard() {
            Ok(snap) => {
                println!("info {:?} current=0x{:04x} writable={}", snap.info, snap.current, snap.writable);
                println!("dir {:?}", snap.directory);
                for p in &snap.profiles {
                    println!(" sector {} en={} crc={} name='{}' rate={}Hz dpi={:?} def={} shift={} snap={}", p.sector, p.enabled, p.crc_ok, p.name, p.report_rate_hz, p.dpi, p.default_dpi, p.shift_dpi, p.angle_snapping);
                    for (i, b) in p.buttons.iter().enumerate() { println!("   btn{i}: {}   | gshift: {}", b.label(), p.gshift[i].label()); }
                    println!("   leds {:?} {:?}", p.leds[0].effect(), p.leds[1].effect());
                }
                let dir = mk_core::config::data_dir().join("backups");
                std::fs::create_dir_all(&dir).unwrap();
                let path = dir.join(format!("{}-{}.json", dev.unit_id, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()));
                std::fs::write(&path, serde_json::to_vec_pretty(&snap).unwrap()).unwrap();
                println!("backup -> {}", path.display());
            }
            Err(e) => println!("error {e}"),
        }
    }
}
