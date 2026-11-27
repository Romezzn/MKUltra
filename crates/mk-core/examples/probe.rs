// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Read-only probe: lists every HID++ device with its features and status.
use mk_core::{discovery, hidpp::feature_name, transport::swid, HidApi};

fn main() {
    let api = HidApi::new().expect("hidapi");
    for info in discovery::list_interfaces(&api) {
        println!("interface {} '{}' receiver={}", info.id(), info.product, info.is_receiver());
        for dev in discovery::connect_interface(&api, &info, swid::CLI) {
            println!("  [{:#04x}] {} ({:?}) key={}", dev.index, dev.name, dev.kind, dev.key());
            let feats: Vec<String> = dev.feature_list.iter().map(|f| format!("{f:04x}{}", match feature_name(*f) { "" => String::new(), n => format!("({n})") })).collect();
            println!("    features: {}", feats.join(" "));
            println!("    caps: {}", serde_json::to_string(&dev.caps).unwrap());
            println!("    status: {}", serde_json::to_string(&dev.read_status()).unwrap());
        }
    }
}
