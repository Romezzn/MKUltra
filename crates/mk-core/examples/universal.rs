// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read-only: mice and keyboards of any brand, as the app and service see them.
//! MKULTRA_OPENMOUSE_ALL=1 also routes Logitech HID++ devices through OpenMouse.
fn main() {
    let mut u = mk_core::openmouse::Universal::new().expect("engine");
    u.rescan();
    for d in u.devices().to_vec() {
        println!("{} {:?} '{}' ({}) -> {}", d.key, d.kind, d.name, d.manufacturer, d.brand.clone().unwrap_or("sin driver".into()));
        if d.configurable() && std::env::args().any(|a| a == "status") {
            match u.status(&d.key) {
                Ok(v) => println!("   dpi={} polling={} stages={} battery={}", v["dpi"], v["pollingRateHz"], v["dpiStages"], v["batteryPercent"]),
                Err(e) => println!("   status: {e}"),
            }
        }
    }
}
