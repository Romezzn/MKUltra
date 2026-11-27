// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! The enforcement loop.
//!
//! Every tick it: reloads the config if the file changed, rescans the HID bus
//! for new/removed interfaces, watches receiver link notifications and pings
//! wireless devices, and re-applies the configuration to any device that is
//! new, reconnected, woke up, or whose configuration changed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use mk_core::apply::apply;
use mk_core::config::{config_path, Config};
use mk_core::discovery::{self, InterfaceInfo};
use mk_core::hidpp::LogiDevice;
use mk_core::transport::swid;
use mk_core::HidApi;

const TICK: Duration = Duration::from_millis(1500);
const PING_EVERY: Duration = Duration::from_secs(6);

struct Tracked {
    dev: LogiDevice,
    online: bool,
    applied: Option<mk_core::config::DeviceConfig>,
    last_ping: Instant,
}

struct Iface {
    info: InterfaceInfo,
    /// Kept open even with no device yet, to hear receiver link notices.
    transport: Arc<mk_core::transport::Transport>,
    devices: Vec<Tracked>,
}

fn track(dev: LogiDevice) -> Option<Tracked> {
    if !discovery::is_managed(&dev) {
        log::info!("  ignored {} ({:?}): not a mouse or keyboard", dev.name, dev.kind);
        return None;
    }
    log::info!("  {} [{}]", dev.name, dev.key());
    Some(Tracked { dev, online: true, applied: None, last_ping: Instant::now() })
}

pub fn run(stop: Arc<AtomicBool>) {
    log::info!("MKUltra enforcer started, config at {}", config_path().display());
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            log::error!("hidapi init failed: {e}");
            return;
        }
    };
    let mut config = Config::load();
    let mut config_stamp = stamp();
    let mut ifaces: HashMap<String, Iface> = HashMap::new();
    let (hp_tx, hp_rx) = std::sync::mpsc::channel();
    let _watcher = mk_core::hotplug::watch(hp_tx);
    if _watcher.is_none() {
        log::warn!("hot-plug notifications unavailable; relying on periodic scans");
    }

    while !stop.load(Ordering::SeqCst) {
        // 1. Config changes
        let now_stamp = stamp();
        if now_stamp != config_stamp {
            config_stamp = now_stamp;
            config = Config::load();
            log::info!("config reloaded ({} devices)", config.devices.len());
        }

        // 2. Bus changes
        if let Err(e) = api.refresh_devices() {
            log::warn!("refresh failed: {e}");
        }
        let present = discovery::list_interfaces(&api);
        let present_keys: Vec<String> = present.iter().map(discovery::interface_key).collect();
        ifaces.retain(|key, iface| {
            let still = present_keys.contains(key);
            let alive = iface.transport.is_alive();
            if !still || !alive {
                log::info!("interface {key} gone");
            }
            still && alive
        });
        for info in present {
            let key = discovery::interface_key(&info);
            if ifaces.contains_key(&key) {
                continue;
            }
            let Some(transport) = discovery::open_interface(&api, &info, swid::SERVICE) else { continue };
            let found = discovery::probe_interface(&transport, &info);
            log::info!("interface {} -> {} device(s)", info.id(), found.len());
            let devices = found.into_iter().filter_map(track).collect();
            ifaces.insert(key, Iface { info, transport, devices });
        }

        // 3. Link state + enforcement
        for iface in ifaces.values_mut() {
            let notes = iface.transport.take_notifications();
            // A wireless device that was off when we scanned has just come up.
            if iface.info.is_receiver() {
                for n in &notes {
                    if let Some((idx, true)) = discovery::link_notice(n) {
                        if !iface.devices.iter().any(|t| t.dev.index == idx) {
                            std::thread::sleep(Duration::from_millis(300));
                            if let Some(t) = discovery::connect_index(&iface.transport, &iface.info, idx).and_then(track) {
                                log::info!("{} connected", t.dev.name);
                                iface.devices.push(t);
                            }
                        }
                    }
                }
            }
            for t in iface.devices.iter_mut() {
                for n in &notes {
                    // HID++ 1.0 device connection notification: [0x10|0x11, idx, 0x41, flags, ...]
                    if n.len() > 3 && n[1] == t.dev.index && n[2] == 0x41 {
                        let link_up = n[3] & 0x40 == 0;
                        if link_up && !t.online {
                            log::info!("{} reconnected", t.dev.name);
                        }
                        if link_up {
                            t.applied = None; // the device may have reset its state
                        }
                        t.online = link_up;
                    }
                }
                if iface.info.is_receiver() && t.last_ping.elapsed() >= PING_EVERY {
                    t.last_ping = Instant::now();
                    let up = t.dev.ping();
                    if up && !t.online {
                        log::info!("{} woke up", t.dev.name);
                        t.applied = None;
                    }
                    t.online = up;
                }
                if !t.online {
                    continue;
                }
                let Some(cfg) = config.devices.get(&t.dev.key()) else { continue };
                if !cfg.enforce || t.applied.as_ref() == Some(cfg) {
                    continue;
                }
                let report = apply(&t.dev, cfg);
                if report.ok() {
                    log::info!("{}: applied [{}]", t.dev.name, report.applied.join(", "));
                    t.applied = Some(cfg.clone());
                } else {
                    log::warn!("{}: applied [{}], failed [{}]", t.dev.name, report.applied.join(", "), report.failed.join("; "));
                    // Retry next ping window rather than hammering a busy device.
                    t.applied = Some(cfg.clone());
                    t.online = false;
                }
            }
        }

        // Sleep until the next tick, or wake early when a HID device is plugged in.
        if hp_rx.recv_timeout(TICK).is_ok() {
            std::thread::sleep(Duration::from_millis(400)); // let the burst of collections settle
            while hp_rx.try_recv().is_ok() {}
        }
    }
    log::info!("MKUltra enforcer stopped");
}

fn stamp() -> Option<SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}
