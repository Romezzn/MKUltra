// SPDX-License-Identifier: AGPL-3.0-or-later
//! Write-path check that changes nothing: re-sends the mouse's current polling
//! rate through its OpenMouse driver and reads the status back.
//! Note: some drivers switch the mouse to software (host) mode before writing
//! (OpenMouse's Logitech driver does); restore with the restore_onboard example.
fn main() {
    let mut u = mk_core::openmouse::Universal::new().expect("engine");
    u.rescan();
    let Some(d) = u.devices().iter().find(|d| d.configurable() && d.kind == mk_core::openmouse::InputKind::Mouse).cloned() else {
        println!("no configurable mouse (set MKULTRA_OPENMOUSE_ALL=1 for Logitech)");
        return;
    };
    let before = u.status(&d.key).expect("status");
    let hz = before["pollingRateHz"].as_u64().expect("polling");
    let t = std::time::Instant::now();
    let r = u.call(&d.key, "setPollingRate", serde_json::json!([hz]));
    println!("{}: setPollingRate({hz}) -> {:?} in {} ms", d.name, r, t.elapsed().as_millis());
    let after = u.status(&d.key).expect("status");
    println!("before: {} Hz / {} dpi  after: {} Hz / {} dpi", before["pollingRateHz"], before["dpi"], after["pollingRateHz"], after["dpi"]);
}
