// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reversible check of "activate an onboard profile" from software mode:
//! records mode/DPI, activates a profile the way the app does, verifies, then
//! puts the mouse back exactly as it was.  usage: activate_check <sector>
use mk_core::hidpp::{DeviceKind, OnboardMode};
use mk_core::{discovery, transport::swid, HidApi};
fn main() {
    let sector: u16 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1);
    let api = HidApi::new().unwrap();
    let dev = discovery::discover(&api, swid::CLI).into_iter().find(|d| d.kind == DeviceKind::Mouse).expect("mouse");
    let mode0 = dev.read_onboard_mode().unwrap();
    let dpi0 = dev.read_status().dpi;
    let cur0 = dev.current_profile().unwrap();
    println!("before: mode={mode0:?} dpi={dpi0:?} profile={cur0:#06x}");
    println!("activate in current mode (old app behaviour): {:?}", dev.set_current_profile(sector));
    if mode0 != OnboardMode::Onboard {
        println!("set onboard: {:?}", dev.set_onboard_mode(OnboardMode::Onboard));
    }
    println!("activate {sector}: {:?}", dev.set_current_profile(sector));
    println!("now: mode={:?} dpi={:?} profile={:#06x}", dev.read_onboard_mode().ok(), dev.read_status().dpi, dev.current_profile().unwrap_or(0));
    // restore
    if mode0 == OnboardMode::Onboard {
        let _ = dev.set_current_profile(cur0);
    } else {
        let _ = dev.set_onboard_mode(mode0);
        if let Some(d) = dpi0 {
            let _ = dev.set_dpi(d);
        }
    }
    println!("restored: mode={:?} dpi={:?} profile={:#06x}", dev.read_onboard_mode().ok(), dev.read_status().dpi, dev.current_profile().unwrap_or(0));
}
