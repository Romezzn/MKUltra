// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read-only: CRC check of the onboard directory and profile sectors.
use mk_core::hidpp::DeviceKind;
use mk_core::{discovery, onboard, transport::swid, HidApi};
fn main() {
    let api = HidApi::new().unwrap();
    let dev = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == DeviceKind::Mouse).expect("mouse");
    let size = dev.onboard_info().unwrap().sector_size as usize;
    for sector in [0u16, 1, 0x0101] {
        let raw = dev.read_sector(sector, size).unwrap();
        let calc = onboard::crc16(&raw);
        let stored = u16::from_be_bytes([raw[size - 2], raw[size - 1]]);
        println!("sector {sector:#06x}: crc stored {stored:04x} calc {calc:04x} {}", if calc == stored { "OK" } else { "MAL" });
        if sector == 0 {
            println!("   {}", raw[..24].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
        }
    }
}
