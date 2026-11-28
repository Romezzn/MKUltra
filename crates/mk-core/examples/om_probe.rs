// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Read-only: every mouse/keyboard interface of any brand, and which
//! OpenMouse driver would handle it.
//!   om_probe                 list
//!   om_probe status <vid:pid> open the matching interface and print readStatus()
use mk_core::openmouse::{scan_interfaces, Engine};
use mk_core::HidApi;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let api = HidApi::new().unwrap();
    let mut list = scan_interfaces(&api);
    for (i, iface) in list.iter_mut().enumerate() {
        iface.handle = i as u32 + 1;
    }
    let t = std::time::Instant::now();
    let mut engine = Engine::new().expect("engine");
    println!("engine ready in {} ms", t.elapsed().as_millis());
    for (kind, brands) in engine.brands() {
        println!("{kind}: {} marcas", brands.len());
    }
    engine.set_interfaces(&list).unwrap();

    for iface in &list {
        let driver = engine.driver_for(iface.handle);
        let kind = iface.input_kind();
        if kind.is_none() && driver.is_none() {
            continue;
        }
        println!(
            "[{}] {:04x}:{:04x} if{} {:?} '{}' -> {}",
            iface.handle,
            iface.vendor_id,
            iface.product_id,
            iface.interface,
            kind,
            iface.product_name,
            driver.map(|d| format!("{} {} (score {})", d.kind, d.brand, d.score)).unwrap_or_else(|| "sin driver".into())
        );
        for c in &iface.collections {
            let ids = |r: &Vec<mk_core::openmouse::hidinfo::ReportInfo>| r.iter().map(|x| format!("{:02x}", x.report_id)).collect::<Vec<_>>().join(",");
            println!(
                "      {:04x}:{:04x} in[{}] out[{}] feat[{}] len {}/{}/{}",
                c.usage_page,
                c.usage,
                ids(&c.input_reports),
                ids(&c.output_reports),
                ids(&c.feature_reports),
                c.input_len,
                c.output_len,
                c.feature_len
            );
        }
    }

    if args.first().map(String::as_str) == Some("status") {
        let want = args.get(1).expect("vid:pid");
        let mut candidates: Vec<_> = list
            .iter()
            .filter(|i| format!("{:04x}:{:04x}", i.vendor_id, i.product_id) == want.to_lowercase())
            .filter_map(|i| engine.driver_for(i.handle).map(|d| (i.handle, d)))
            .collect();
        candidates.sort_by_key(|(_, d)| -d.score);
        let Some((h, d)) = candidates.first().cloned() else {
            println!("ningún driver para {want}");
            return;
        };
        println!("\nabriendo [{h}] con {} {} ...", d.kind, d.brand);
        let t = std::time::Instant::now();
        match engine.open(h) {
            Ok(info) => println!("abierto en {} ms: {} / métodos: {}", t.elapsed().as_millis(), info.brand, info.methods.join(", ")),
            Err(e) => {
                println!("open falló: {e}");
                return;
            }
        }
        let t = std::time::Instant::now();
        match engine.status(h) {
            Ok(v) => println!("readStatus en {} ms:\n{}", t.elapsed().as_millis(), serde_json::to_string_pretty(&v).unwrap()),
            Err(e) => println!("readStatus falló: {e}"),
        }
        engine.close(h);
    }
}
