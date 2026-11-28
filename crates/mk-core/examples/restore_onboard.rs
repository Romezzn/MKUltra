// SPDX-License-Identifier: AGPL-3.0-or-later
//! Put the mouse back in onboard mode on a given profile and DPI level.
//! usage: restore_onboard <profile sector hex, e.g. 0101> <dpi index>
use mk_core::{discovery, hidpp::DeviceKind, transport::swid, HidApi};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let sector = u16::from_str_radix(&a[0], 16).unwrap();
    let idx: u8 = a[1].parse().unwrap();
    let api = HidApi::new().unwrap();
    let dev = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == DeviceKind::Mouse).expect("mouse");
    let f = 0x8100;
    let [hi, lo] = sector.to_be_bytes();
    println!("mode onboard: {:?}", dev.feature_call(f, 1, &[1]).map(|_| ()));
    println!("profile {sector:04x}: {:?}", dev.feature_call(f, 3, &[hi, lo]).map(|_| ()));
    println!("dpi index {idx}: {:?}", dev.feature_call(f, 13, &[idx]).map(|_| ()));
    let st = dev.read_status();
    println!("now: dpi={:?} mode={:?} profile={:?} index={:?}", st.dpi, st.onboard_mode, dev.feature_call(f, 4, &[]).map(|r| r[..2].to_vec()), dev.feature_call(f, 12, &[]).map(|r| r[0]));
}
