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
/// Devices of other brands (OpenMouse drivers): bus rescan and verification.
const GENERIC_SCAN_EVERY: Duration = Duration::from_secs(10);
const GENERIC_VERIFY_EVERY: Duration = Duration::from_secs(30);

/// What the service last pushed to a generic device.
struct GenericState {
    applied: Option<mk_core::config::GenericConfig>,
    last_verify: Instant,
}

/// Setters whose effect `readStatus()` reports, to notice a device that
/// forgot its settings (power cycle, sleep) without a reconnect event.
const VERIFIABLE: [(&str, &str); 2] = [("setDpi", "dpi"), ("setPollingRate", "pollingRateHz")];

fn generic_drifted(u: &mut mk_core::openmouse::Universal, key: &str, cfg: &mk_core::config::GenericConfig) -> bool {
    let checks: Vec<(&str, serde_json::Value)> = VERIFIABLE
        .iter()
        .filter_map(|(setter, field)| cfg.get(setter).and_then(|a| a.get(0)).map(|v| (*field, v.clone())))
        .collect();
    if checks.is_empty() {
        return false;
    }
    match u.status(key) {
        Ok(st) => checks.iter().any(|(field, want)| st[*field].as_f64() != want.as_f64()),
        Err(_) => {
            u.reset(key); // asleep or gone: reopen next time
            false
        }
    }
}

/// Apply saved configurations to devices handled by OpenMouse drivers.
fn enforce_generic(
    u: &mut mk_core::openmouse::Universal,
    config: &Config,
    states: &mut HashMap<String, GenericState>,
    verify: bool,
) {
    let devices: Vec<_> = u.devices().iter().filter(|d| d.configurable()).cloned().collect();
    states.retain(|k, _| devices.iter().any(|d| &d.key == k));
    for d in devices {
        let Some(cfg) = config.generic.get(&d.key) else { continue };
        if !cfg.enforce || cfg.calls.is_empty() {
            continue;
        }
        let st = states.entry(d.key.clone()).or_insert(GenericState { applied: None, last_verify: Instant::now() });
        let mut due = st.applied.as_ref() != Some(cfg);
        if !due && verify && st.last_verify.elapsed() >= GENERIC_VERIFY_EVERY {
            st.last_verify = Instant::now();
            if generic_drifted(u, &d.key, cfg) {
                log::info!("{}: settings drifted, re-applying", d.name);
                due = true;
            }
        }
        if !due {
            continue;
        }
        let (ok, failed) = u.apply(&d.key, cfg);
        if failed.is_empty() {
            log::info!("{} ({}): applied [{}]", d.name, d.brand.clone().unwrap_or_default(), ok.join(", "));
        } else {
            log::warn!("{}: applied [{}], failed [{}]", d.name, ok.join(", "), failed.join("; "));
            u.reset(&d.key);
        }
        // Even on failure: retry at the next verification, not every tick.
        st.applied = Some(cfg.clone());
        st.last_verify = Instant::now();
    }
}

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
    /// Last time the empty slots were probed again.
    last_probe: Instant,
    /// Slots holding something that is not a mouse or keyboard.
    ignored: Vec<u8>,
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
    let mut universal = match mk_core::openmouse::Universal::new() {
        Ok(u) => {
            let brands: usize = u.engine.brands().iter().map(|(_, b)| b.len()).sum();
            log::info!("OpenMouse engine ready ({brands} driver brands)");
            Some(u)
        }
        Err(e) => {
            log::error!("OpenMouse engine unavailable: {e}");
            None
        }
    };
    let mut generic_states: HashMap<String, GenericState> = HashMap::new();
    let mut last_generic_scan = Instant::now() - GENERIC_SCAN_EVERY;
    let mut generic_bus_changed = false;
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
            ifaces.insert(key, Iface { info, transport, devices, last_probe: Instant::now(), ignored: Vec::new() });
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
            // At boot a device may not answer yet when its interface appears,
            // and a receiver does not always announce a device that was
            // already linked. Probe the empty slots again now and then.
            if iface.last_probe.elapsed() >= PING_EVERY {
                iface.last_probe = Instant::now();
                let slots: Vec<u8> = if iface.info.is_receiver() { (1..=6).collect() } else { vec![0xff] };
                for idx in slots {
                    if iface.ignored.contains(&idx) || iface.devices.iter().any(|t| t.dev.index == idx) {
                        continue;
                    }
                    if let Some(dev) = discovery::connect_index(&iface.transport, &iface.info, idx) {
                        match track(dev) {
                            Some(t) => {
                                log::info!("{} found", t.dev.name);
                                iface.devices.push(t);
                            }
                            None => iface.ignored.push(idx),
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

        // 4. Every other brand, through the OpenMouse drivers.
        if let Some(u) = universal.as_mut() {
            if generic_bus_changed || last_generic_scan.elapsed() >= GENERIC_SCAN_EVERY {
                generic_bus_changed = false;
                last_generic_scan = Instant::now();
                let (added, removed) = u.rescan();
                for k in &added {
                    if let Some(d) = u.device(k) {
                        log::info!("{} [{}] -> {}", d.name, d.key, d.brand.clone().unwrap_or_else(|| "no OpenMouse driver".into()));
                    }
                    generic_states.remove(k); // (re)connected: apply again
                }
                for k in &removed {
                    log::info!("{k} gone");
                }
            }
            enforce_generic(u, &config, &mut generic_states, true);
            u.pump();
        }

        // Sleep until the next tick, or wake early when a HID device is plugged in.
        if hp_rx.recv_timeout(TICK).is_ok() {
            std::thread::sleep(Duration::from_millis(400)); // let the burst of collections settle
            while hp_rx.try_recv().is_ok() {}
            generic_bus_changed = true;
        }
    }
    log::info!("MKUltra enforcer stopped");
}

fn stamp() -> Option<SystemTime> {
    std::fs::metadata(config_path()).and_then(|m| m.modified()).ok()
}
