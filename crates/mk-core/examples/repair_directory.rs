// SPDX-License-Identifier: AGPL-3.0-or-later
//! WRITES FLASH: repair the mouse's onboard directory when it fails its CRC
//! (backup of the original sector in ProgramData\MKUltra\backups first), then
//! check that a stored profile can be activated and put the mouse back in the
//! mode/DPI it was in.
use mk_core::hidpp::{DeviceKind, OnboardMode};
use mk_core::{discovery, onboard, transport::swid, HidApi};
fn main() {
    let api = HidApi::new().unwrap();
    let dev = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == DeviceKind::Mouse).expect("mouse");
    let size = dev.onboard_info().unwrap().sector_size as usize;
    let mode0 = dev.read_onboard_mode().unwrap();
    let dpi0 = dev.read_status().dpi;
    println!("before: mode={mode0:?} dpi={dpi0:?}");

    let old = dev.read_sector(0, size).unwrap();
    let dir = mk_core::config::data_dir().join("backups");
    std::fs::create_dir_all(&dir).unwrap();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let path = dir.join(format!("{}-directorio-original-{t}.bin", dev.unit_id));
    std::fs::write(&path, &old).unwrap();
    println!("backup: {}", path.display());

    match dev.repair_directory() {
        Ok(_) => println!("repair: OK"),
        Err(e) => {
            println!("repair: {e}");
            return;
        }
    }
    let now = dev.read_sector(0, size).unwrap();
    let mut check = now.clone();
    onboard::apply_crc(&mut check);
    println!("directory crc valid: {}  entries: {:?}", check == now, onboard::parse_directory(&now));

    println!("set onboard: {:?}", dev.set_onboard_mode(OnboardMode::Onboard));
    println!("activate 1: {:?}", dev.set_current_profile(1));
    std::thread::sleep(std::time::Duration::from_millis(300));
    println!("now: profile={:#06x} dpi={:?}", dev.current_profile().unwrap_or(0), dev.read_status().dpi);

    if mode0 == OnboardMode::Host {
        let _ = dev.set_onboard_mode(OnboardMode::Host);
        if let Some(d) = dpi0 {
            let _ = dev.set_dpi(d);
        }
    }
    println!("restored: mode={:?} dpi={:?}", dev.read_onboard_mode().ok(), dev.read_status().dpi);
}
