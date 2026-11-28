// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Device I/O thread. The UI never touches HID directly: it sends commands and
//! receives snapshots, so a slow or sleeping device can't freeze a frame.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mk_core::apply::apply_changes;
use mk_core::config::DeviceConfig;
use mk_core::discovery;
use mk_core::hidpp::{Capabilities, DeviceKind, LogiDevice, Status};
use mk_core::onboard::{OnboardSnapshot, ProfileV1};
use mk_core::transport::swid;
use mk_core::HidApi;

#[derive(Clone)]
pub struct Snapshot {
    pub key: String,
    pub name: String,
    pub kind: DeviceKind,
    pub caps: Capabilities,
    pub status: Status,
    pub features: Vec<u16>,
    pub product_id: u16,
    pub via_receiver: bool,
    pub online: bool,
}

/// A mouse or keyboard of any brand (OpenMouse driver, or none).
#[derive(Clone)]
pub struct GenericSnap {
    pub key: String,
    pub name: String,
    pub manufacturer: String,
    pub kind: DeviceKind,
    pub vendor_id: u16,
    pub product_id: u16,
    /// Driver brand, when an OpenMouse driver claims the device.
    pub brand: Option<String>,
    /// The driver's methods (empty until opened).
    pub methods: Vec<String>,
    /// DPI values the sensor accepts, when the driver lists them.
    pub dpi_options: Vec<u32>,
    /// Why the driver could not be opened, if it could not.
    pub error: Option<String>,
}

impl GenericSnap {
    pub fn configurable(&self) -> bool {
        self.brand.is_some()
    }
    pub fn has(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }
}

pub enum Command {
    Rescan,
    /// Call an OpenMouse driver method live, e.g. `setDpi([1600])`.
    GenericCall { key: String, method: String, args: serde_json::Value },
    /// Read the device's status again now.
    GenericRefresh { key: String },
    /// Live-apply `config` (diffed against what this session last sent).
    Apply { key: String, config: DeviceConfig },
    /// Forget what was sent so the next Apply pushes everything.
    Resync { key: String },
    /// Declare what the device already has, so the first Apply only sends
    /// what the user actually changed.
    Baseline { key: String, config: DeviceConfig },
    ReadOnboard { key: String },
    /// WRITES FLASH (after a timestamped backup of the whole onboard memory).
    WriteProfile { key: String, profile: ProfileV1 },
    SetCurrentProfile { key: String, sector: u16 },
    /// WRITES FLASH: rebuild a directory that fails its CRC (after a backup).
    RepairDirectory { key: String },
}

pub enum Event {
    Devices(Vec<Snapshot>),
    Status { key: String, status: Status, online: bool },
    Log { ok: bool, text: String },
    Onboard { key: String, result: Result<OnboardSnapshot, String> },
    /// A mouse/keyboard appeared after startup.
    Arrived { key: String },
    /// Mice/keyboards handled through OpenMouse (or without a driver).
    Generic(Vec<GenericSnap>),
    /// A generic device's `readStatus()`.
    GenericStatus { key: String, result: Result<serde_json::Value, String> },
}

pub struct Worker {
    pub tx: Sender<Command>,
    pub rx: Receiver<Event>,
}

const STATUS_EVERY: Duration = Duration::from_secs(4);
/// Safety net in case a hot-plug notification is missed.
const FALLBACK_SCAN: Duration = Duration::from_secs(15);
const HOTPLUG_SETTLE: Duration = Duration::from_millis(400);
const GENERIC_STATUS_EVERY: Duration = Duration::from_secs(6);

pub fn spawn(ctx: egui::Context) -> Worker {
    let (tx, cmd_rx) = mpsc::channel::<Command>();
    let (evt_tx, rx) = mpsc::channel::<Event>();
    std::thread::Builder::new()
        .name("mk-devices".into())
        .spawn(move || run(cmd_rx, evt_tx, ctx))
        .expect("spawn worker");
    Worker { tx, rx }
}

struct Iface {
    info: discovery::InterfaceInfo,
    transport: Arc<mk_core::transport::Transport>,
}

/// Add a device if it is a mouse or keyboard; anything else is ignored.
/// Returns true when the device list changed.
fn adopt(devices: &mut HashMap<String, Live>, dev: LogiDevice, initial: bool, send: &dyn Fn(Event)) -> bool {
    if !discovery::is_managed(&dev) {
        log::debug!("ignored {} ({:?})", dev.name, dev.kind);
        return false;
    }
    let key = dev.key();
    if devices.contains_key(&key) {
        return false;
    }
    if !initial {
        let kind = if dev.kind == DeviceKind::Keyboard { "teclado" } else { "ratón" };
        send(Event::Log { ok: true, text: format!("Nuevo {kind} detectado: {}", dev.name) });
        send(Event::Arrived { key: key.clone() });
    }
    devices.insert(key, Live { dev, sent: None, online: true });
    true
}

struct Live {
    dev: LogiDevice,
    sent: Option<DeviceConfig>,
    online: bool,
}

fn run(cmd_rx: Receiver<Command>, tx: Sender<Event>, ctx: egui::Context) {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            let _ = tx.send(Event::Log { ok: false, text: format!("No se pudo iniciar HID: {e}") });
            return;
        }
    };
    let mut devices: HashMap<String, Live> = HashMap::new();
    let mut ifaces: HashMap<String, Iface> = HashMap::new();
    let mut last_status = Instant::now() - STATUS_EVERY;
    let mut last_scan = Instant::now() - FALLBACK_SCAN;
    let mut initial = true;
    let (hp_tx, hp_rx) = mpsc::channel();
    let _watcher = mk_core::hotplug::watch(hp_tx);
    let mut hotplug_at: Option<Instant> = None;
    let mut universal = match mk_core::openmouse::Universal::new() {
        Ok(u) => Some(u),
        Err(e) => {
            let _ = tx.send(Event::Log { ok: false, text: format!("Motor OpenMouse no disponible: {e}") });
            None
        }
    };
    let mut generic: Vec<GenericSnap> = Vec::new();
    let mut last_generic_status = Instant::now();
    let send = move |e: Event| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };

    loop {
        // Commands: drain everything, keep only the newest Apply per device.
        let mut pending_apply: HashMap<String, DeviceConfig> = HashMap::new();
        // Newest call per (device, method): slider drags coalesce.
        let mut pending_generic: Vec<(String, String, serde_json::Value)> = Vec::new();
        let mut refresh: Vec<String> = Vec::new();
        let mut rescan = false;
        loop {
            match cmd_rx.recv_timeout(Duration::from_millis(40)) {
                Ok(cmd) => route(cmd, &mut devices, &mut pending_apply, &mut pending_generic, &mut refresh, &mut rescan, &send),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if !pending_apply.is_empty() || !pending_generic.is_empty() {
                // Keep draining quickly so slider drags coalesce.
                while let Ok(cmd) = cmd_rx.try_recv() {
                    route(cmd, &mut devices, &mut pending_apply, &mut pending_generic, &mut refresh, &mut rescan, &send);
                }
                break;
            }
        }

        if let Some(u) = universal.as_mut() {
            for (key, method, args) in pending_generic {
                let name = generic.iter().find(|g| g.key == key).map(|g| g.name.clone()).unwrap_or_default();
                match u.call(&key, &method, args.clone()) {
                    Ok(_) => send(Event::Log { ok: true, text: format!("{name} ← {method}({})", args_text(&args)) }),
                    Err(e) => send(Event::Log { ok: false, text: format!("{name}: {method}: {e}") }),
                }
                if !refresh.contains(&key) {
                    refresh.push(key);
                }
            }
            for key in refresh {
                let result = u.status(&key).map_err(|e| e.to_string());
                send(Event::GenericStatus { key, result });
            }
            u.pump();
        }

        for (key, config) in pending_apply {
            let Some(live) = devices.get_mut(&key) else { continue };
            let report = apply_changes(&live.dev, live.sent.as_ref(), &config);
            if !report.failed.is_empty() {
                send(Event::Log { ok: false, text: format!("{}: {}", live.dev.name, report.failed.join("; ")) });
            } else if !report.applied.is_empty() {
                send(Event::Log { ok: true, text: format!("{} ← {}", live.dev.name, report.applied.join(", ")) });
            }
            live.sent = Some(config);
        }

        // Hot-plug events arrive in bursts (one per HID collection): wait for
        // the burst to settle, then rescan once.
        while hp_rx.try_recv().is_ok() {
            hotplug_at = Some(Instant::now());
        }
        let dead = ifaces.values().any(|i| !i.transport.is_alive());
        let settle = hotplug_at.is_some_and(|t| t.elapsed() >= HOTPLUG_SETTLE);
        let mut changed = false;
        if rescan || settle || dead || last_scan.elapsed() >= FALLBACK_SCAN {
            hotplug_at = None;
            last_scan = Instant::now();
            let _ = api.refresh_devices();
            let present = discovery::list_interfaces(&api);
            let present_keys: Vec<String> = present.iter().map(discovery::interface_key).collect();

            // Interfaces that went away (unplugged, or handles broken by sleep).
            let gone: Vec<String> = ifaces
                .iter()
                .filter(|(k, i)| !present_keys.contains(k) || !i.transport.is_alive())
                .map(|(k, _)| k.clone())
                .collect();
            for k in gone {
                if let Some(iface) = ifaces.remove(&k) {
                    devices.retain(|_, l| {
                        let on_it = Arc::ptr_eq(&l.dev.transport, &iface.transport);
                        if on_it {
                            send(Event::Log { ok: false, text: format!("Desconectado: {}", l.dev.name) });
                        }
                        !on_it
                    });
                    changed = true;
                }
            }
            // New interfaces, and on a manual rescan any silent receiver slot.
            for info in present {
                let key = discovery::interface_key(&info);
                if !ifaces.contains_key(&key) {
                    let Some(transport) = discovery::open_interface(&api, &info, swid::GUI) else { continue };
                    for dev in discovery::probe_interface(&transport, &info) {
                        changed |= adopt(&mut devices, dev, initial, &send);
                    }
                    ifaces.insert(key, Iface { info, transport });
                } else if rescan {
                    let iface = &ifaces[&key];
                    if iface.info.is_receiver() {
                        for idx in 1..=6u8 {
                            let known = devices.values().any(|l| Arc::ptr_eq(&l.dev.transport, &iface.transport) && l.dev.index == idx);
                            if !known {
                                if let Some(dev) = discovery::connect_index(&iface.transport, &iface.info, idx) {
                                    changed |= adopt(&mut devices, dev, initial, &send);
                                }
                            }
                        }
                    }
                }
            }
            if let Some(u) = universal.as_mut() {
                let (added, removed) = u.rescan();
                if !added.is_empty() || !removed.is_empty() || initial {
                    for key in &removed {
                        if let Some(g) = generic.iter().find(|g| &g.key == key) {
                            send(Event::Log { ok: false, text: format!("Desconectado: {}", g.name) });
                        }
                    }
                    generic = generic_snaps(u);
                    for key in &added {
                        if initial {
                            continue;
                        }
                        if let Some(g) = generic.iter().find(|g| &g.key == key) {
                            let kind = if g.kind == DeviceKind::Keyboard { "teclado" } else { "ratón" };
                            let brand = g.brand.as_deref().map(|b| format!(" ({b})")).unwrap_or_default();
                            send(Event::Log { ok: true, text: format!("Nuevo {kind} detectado: {}{brand}", g.name) });
                            send(Event::Arrived { key: key.clone() });
                        }
                    }
                    send(Event::Generic(generic.clone()));
                    last_generic_status = Instant::now() - GENERIC_STATUS_EVERY;
                }
            }
            if initial {
                changed = true;
                initial = false;
            }
        }

        // Status of configurable generic devices.
        if let Some(u) = universal.as_mut() {
            if last_generic_status.elapsed() >= GENERIC_STATUS_EVERY && crate::window::VISIBLE.load(std::sync::atomic::Ordering::SeqCst) {
                last_generic_status = Instant::now();
                let keys: Vec<String> = generic.iter().filter(|g| g.configurable()).map(|g| g.key.clone()).collect();
                let mut opened_now = false;
                for key in keys {
                    let was_open = u.opened(&key).is_some();
                    let result = u.status(&key).map_err(|e| e.to_string());
                    opened_now |= !was_open && u.opened(&key).is_some();
                    if let Some(g) = generic.iter_mut().find(|g| g.key == key) {
                        let err = result.as_ref().err().cloned();
                        if g.error != err {
                            g.error = err;
                            opened_now = true;
                        }
                    }
                    send(Event::GenericStatus { key, result });
                }
                if opened_now {
                    generic = refresh_methods(u, std::mem::take(&mut generic));
                    send(Event::Generic(generic.clone()));
                }
            }
        }

        // Wireless devices switching on/off behind a receiver.
        for iface in ifaces.values() {
            if !iface.info.is_receiver() {
                continue;
            }
            for n in iface.transport.take_notifications() {
                let Some((idx, up)) = discovery::link_notice(&n) else { continue };
                let existing = devices.values_mut().find(|l| Arc::ptr_eq(&l.dev.transport, &iface.transport) && l.dev.index == idx);
                match existing {
                    Some(l) => {
                        if l.online != up {
                            l.online = up;
                            last_status = Instant::now() - STATUS_EVERY; // refresh status now
                        }
                    }
                    None if up => {
                        // Give the device a moment to finish its link handshake.
                        std::thread::sleep(Duration::from_millis(300));
                        if let Some(dev) = discovery::connect_index(&iface.transport, &iface.info, idx) {
                            changed |= adopt(&mut devices, dev, false, &send);
                        }
                    }
                    None => {}
                }
            }
        }

        if changed {
            let mut snaps: Vec<Snapshot> = devices.iter().map(|(k, l)| snapshot(k, l)).collect();
            snaps.sort_by_key(|s| (s.kind != DeviceKind::Mouse, s.name.clone()));
            send(Event::Devices(snaps));
            last_status = Instant::now();
        }

        // No status polling while the window is hidden in the tray or minimized.
        if last_status.elapsed() >= STATUS_EVERY && crate::window::VISIBLE.load(std::sync::atomic::Ordering::SeqCst) {
            last_status = Instant::now();
            for (key, live) in devices.iter_mut() {
                live.online = !live.dev.via_receiver || live.dev.ping();
                let status = if live.online { live.dev.read_status() } else { Status::default() };
                send(Event::Status { key: key.clone(), status, online: live.online });
            }
        }
    }
}

fn route(
    cmd: Command,
    devices: &mut HashMap<String, Live>,
    pending_apply: &mut HashMap<String, DeviceConfig>,
    pending_generic: &mut Vec<(String, String, serde_json::Value)>,
    refresh: &mut Vec<String>,
    rescan: &mut bool,
    send: &dyn Fn(Event),
) {
    match cmd {
        Command::GenericCall { key, method, args } => {
            pending_generic.retain(|(k, m, _)| !(k == &key && m == &method));
            pending_generic.push((key, method, args));
        }
        Command::GenericRefresh { key } => {
            if !refresh.contains(&key) {
                refresh.push(key);
            }
        }
        other => handle(other, devices, pending_apply, rescan, send),
    }
}

fn args_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Array(a) => a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

fn generic_snaps(u: &mut mk_core::openmouse::Universal) -> Vec<GenericSnap> {
    let list: Vec<GenericSnap> = u
        .devices()
        .iter()
        .map(|d| GenericSnap {
            key: d.key.clone(),
            name: d.name.clone(),
            manufacturer: d.manufacturer.clone(),
            kind: if d.kind == mk_core::openmouse::InputKind::Keyboard { DeviceKind::Keyboard } else { DeviceKind::Mouse },
            vendor_id: d.vendor_id,
            product_id: d.product_id,
            brand: d.brand.clone(),
            methods: Vec::new(),
            dpi_options: Vec::new(),
            error: None,
        })
        .collect();
    refresh_methods(u, list)
}

/// Fill in the methods (and DPI list) of drivers that are open.
fn refresh_methods(u: &mut mk_core::openmouse::Universal, mut list: Vec<GenericSnap>) -> Vec<GenericSnap> {
    for g in &mut list {
        let Some(info) = u.opened(&g.key).cloned() else { continue };
        if g.methods.is_empty() && info.methods.iter().any(|m| m == "getDpiOptions") {
            if let Ok(serde_json::Value::Array(a)) = u.call(&g.key, "getDpiOptions", serde_json::json!([])) {
                g.dpi_options = a.iter().filter_map(|v| v.as_u64()).map(|v| v as u32).collect();
            }
        }
        g.methods = info.methods;
    }
    list
}

fn handle(
    cmd: Command,
    devices: &mut HashMap<String, Live>,
    pending_apply: &mut HashMap<String, DeviceConfig>,
    rescan: &mut bool,
    send: &dyn Fn(Event),
) {
    match cmd {
        Command::Rescan => *rescan = true,
        Command::GenericCall { .. } | Command::GenericRefresh { .. } => {}
        Command::Apply { key, config } => {
            pending_apply.insert(key, config);
        }
        Command::Resync { key } => {
            if let Some(l) = devices.get_mut(&key) {
                l.sent = None;
            }
        }
        Command::Baseline { key, config } => {
            if let Some(l) = devices.get_mut(&key) {
                l.sent.get_or_insert(config);
            }
        }
        Command::ReadOnboard { key } => {
            let Some(l) = devices.get(&key) else { return };
            let result = l.dev.read_onboard().map_err(|e| e.to_string());
            if let Ok(snap) = &result {
                backup(&l.dev, snap, "original", false);
            }
            send(Event::Onboard { key, result });
        }
        Command::WriteProfile { key, profile } => {
            let _busy = BusyGuard::new(); // "Salir" from the tray waits for this
            let Some(l) = devices.get(&key) else { return };
            match l.dev.read_onboard() {
                Ok(snap) => backup(&l.dev, &snap, "antes-de-escribir", true),
                Err(e) => {
                    send(Event::Log { ok: false, text: format!("No se pudo hacer copia de seguridad, no escribo: {e}") });
                    return;
                }
            }
            match l.dev.write_profile(&profile) {
                Ok(()) => send(Event::Log { ok: true, text: format!("{}: perfil {} grabado en memoria interna", l.dev.name, profile.sector) }),
                Err(e) => send(Event::Log { ok: false, text: format!("{}: no se grabó el perfil {}: {e}", l.dev.name, profile.sector) }),
            }
            send(Event::Onboard { key, result: l.dev.read_onboard().map_err(|e| e.to_string()) });
        }
        Command::RepairDirectory { key } => {
            let _busy = BusyGuard::new();
            let Some(l) = devices.get(&key) else { return };
            match l.dev.read_onboard() {
                Ok(snap) => backup(&l.dev, &snap, "antes-de-reparar-directorio", true),
                Err(e) => {
                    send(Event::Log { ok: false, text: format!("No se pudo hacer copia de seguridad, no escribo: {e}") });
                    return;
                }
            }
            match l.dev.repair_directory() {
                Ok(_) => send(Event::Log { ok: true, text: format!("{}: directorio de perfiles reparado", l.dev.name) }),
                Err(e) => send(Event::Log { ok: false, text: format!("{}: no se reparó el directorio: {e}", l.dev.name) }),
            }
            send(Event::Onboard { key, result: l.dev.read_onboard().map_err(|e| e.to_string()) });
        }
        Command::SetCurrentProfile { key, sector } => {
            let Some(l) = devices.get(&key) else { return };
            // Running a stored profile is an onboard-mode operation: these
            // devices reject it while in software (host) mode.
            if l.dev.read_onboard_mode().ok() != Some(mk_core::hidpp::OnboardMode::Onboard) {
                match l.dev.set_onboard_mode(mk_core::hidpp::OnboardMode::Onboard) {
                    Ok(()) => send(Event::Log { ok: true, text: format!("{}: modo memoria interna", l.dev.name) }),
                    Err(e) => {
                        send(Event::Log { ok: false, text: format!("{}: no se pudo pasar a memoria interna: {e}", l.dev.name) });
                        return;
                    }
                }
            }
            match l.dev.set_current_profile(sector) {
                Ok(()) => send(Event::Log { ok: true, text: format!("{}: perfil {sector} activo", l.dev.name) }),
                Err(e) => send(Event::Log { ok: false, text: format!("{}: {e}", l.dev.name) }),
            }
            send(Event::Onboard { key, result: l.dev.read_onboard().map_err(|e| e.to_string()) });
        }
    }
}

/// Save the whole onboard snapshot under `ProgramData\MKUltra\backups`.
/// `stamped` = new file each time; otherwise only if it doesn't exist yet.
fn backup(dev: &LogiDevice, snap: &OnboardSnapshot, tag: &str, stamped: bool) {
    let dir = mk_core::config::data_dir().join("backups");
    let _ = std::fs::create_dir_all(&dir);
    let name = if stamped {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        format!("{}-{tag}-{t}.json", dev.unit_id)
    } else {
        format!("{}-{tag}.json", dev.unit_id)
    };
    let path = dir.join(name);
    if stamped || !path.exists() {
        let _ = std::fs::write(path, serde_json::to_vec_pretty(snap).unwrap_or_default());
    }
}

fn snapshot(key: &str, l: &Live) -> Snapshot {
    Snapshot {
        key: key.to_string(),
        name: l.dev.name.clone(),
        kind: l.dev.kind,
        caps: l.dev.caps.clone(),
        status: l.dev.read_status(),
        features: l.dev.feature_list.clone(),
        product_id: l.dev.product_id,
        via_receiver: l.dev.via_receiver,
        online: true,
    }
}

struct BusyGuard;
impl BusyGuard {
    fn new() -> Self {
        crate::window::BUSY.store(true, std::sync::atomic::Ordering::SeqCst);
        BusyGuard
    }
}
impl Drop for BusyGuard {
    fn drop(&mut self) {
        crate::window::BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
