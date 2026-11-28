// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, Color32, RichText, Sense, Stroke, Ui};
use mk_core::config::{Config, DeviceConfig, PerKey};
use mk_core::hidpp::{feature_name, DeviceKind, LedZone, OnboardMode, WheelMode};
use mk_core::layout::{layout_for, Key};
use mk_core::lighting::{LightEffect, Rgb};

use crate::keyboard::{self, Tool};
use crate::service::{self, SvcState};
use crate::theme::{self, alpha, AMBER, CYAN, GREEN, MAGENTA, MUTED, RED, TEXT};
use crate::widgets;
use crate::worker::{self, Command, Event, GenericSnap, Snapshot, Worker};

#[path = "generic_ui.rs"]
mod generic_ui;

/// `[1600, true]` -> `1600, true`.
pub(crate) fn args_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Array(a) => a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KbMode {
    PerKey,
    Effects,
}

pub struct App {
    worker: Worker,
    devices: Vec<Snapshot>,
    selected: Option<String>,
    config: Config,
    edits: HashMap<String, DeviceConfig>,
    log: VecDeque<(Instant, bool, String)>,
    brush: [u8; 3],
    tool: Tool,
    kb_mode: HashMap<String, KbMode>,
    layouts: HashMap<String, Option<Vec<Key>>>,
    svc_state: SvcState,
    svc_checked: Instant,
    svc_job: Arc<Mutex<Option<Result<(), String>>>>,
    svc_busy: bool,
    booted: Instant,
    shot: Option<(String, bool)>,
    onboard: HashMap<String, crate::onboard_ui::OnboardState>,
    /// Devices that appeared after startup, for the "NUEVO" tag.
    arrived: HashMap<String, Instant>,
    macro_ui: crate::macro_ui::MacroUi,
    chrome: crate::chrome::Chrome,
    /// Mice/keyboards of any brand (OpenMouse drivers).
    generic: Vec<GenericSnap>,
    generic_status: HashMap<String, Result<serde_json::Value, String>>,
    generic_edits: HashMap<String, mk_core::config::GenericConfig>,
    /// A stored profile was activated: the device leaves software mode.
    to_onboard: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, instance: Option<crate::window::Instance>, start_hidden: bool) -> Self {
        theme::install(&cc.egui_ctx);
        let chrome = crate::chrome::Chrome::new(cc, instance, start_hidden);
        let worker = worker::spawn(cc.egui_ctx.clone());
        Self {
            worker,
            devices: Vec::new(),
            selected: None,
            config: Config::load(),
            edits: HashMap::new(),
            log: VecDeque::new(),
            brush: [255, 43, 214],
            tool: Tool::Brush,
            kb_mode: HashMap::new(),
            layouts: HashMap::new(),
            svc_state: service::query(),
            svc_checked: Instant::now(),
            svc_job: Arc::new(Mutex::new(None)),
            svc_busy: false,
            booted: Instant::now(),
            shot: std::env::var("MKULTRA_SHOT").ok().map(|p| (p, false)),
            onboard: HashMap::new(),
            arrived: HashMap::new(),
            macro_ui: Default::default(),
            chrome,
            generic: Vec::new(),
            generic_status: HashMap::new(),
            generic_edits: HashMap::new(),
            to_onboard: None,
        }
    }

    fn push_log(&mut self, ok: bool, text: impl Into<String>) {
        self.log.push_front((Instant::now(), ok, text.into()));
        self.log.truncate(40);
    }

    fn pump(&mut self) {
        while let Ok(evt) = self.worker.rx.try_recv() {
            match evt {
                Event::Devices(list) => {
                    for s in &list {
                        let edit = self.edits.entry(s.key.clone()).or_insert_with(|| initial_config(&self.config, s)).clone();
                        let _ = self.worker.tx.send(Command::Baseline { key: s.key.clone(), config: edit });
                    }
                    let generic = &self.generic;
                    if self.selected.as_ref().is_none_or(|k| !list.iter().any(|s| &s.key == k) && !generic.iter().any(|g| &g.key == k)) {
                        self.selected = list.first().map(|s| s.key.clone()).or_else(|| generic.first().map(|g| g.key.clone()));
                    }
                    self.devices = list;
                }
                Event::Status { key, status, online } => {
                    if let Some(s) = self.devices.iter_mut().find(|s| s.key == key) {
                        s.status = status;
                        s.online = online;
                    }
                }
                Event::Log { ok, text } => self.push_log(ok, text),
                Event::Onboard { key, result } => self.onboard.entry(key).or_default().set_snapshot(result),
                Event::Generic(list) => {
                    let devices = &self.devices;
                    if self.selected.as_ref().is_none_or(|k| !devices.iter().any(|s| &s.key == k) && !list.iter().any(|g| &g.key == k)) {
                        self.selected = devices.first().map(|s| s.key.clone()).or_else(|| list.first().map(|g| g.key.clone()));
                    }
                    self.generic_status.retain(|k, _| list.iter().any(|g| &g.key == k));
                    self.generic = list;
                }
                Event::GenericStatus { key, result } => {
                    self.generic_status.insert(key, result);
                }
                Event::Arrived { key } => {
                    // Bring the new device into view.
                    self.selected = Some(key.clone());
                    self.arrived.insert(key, Instant::now());
                }
            }
        }
        if self.svc_checked.elapsed() > Duration::from_secs(3) {
            self.svc_checked = Instant::now();
            self.svc_state = service::query();
        }
        let job = self.svc_job.lock().unwrap().take();
        if let Some(result) = job {
            self.svc_busy = false;
            self.svc_state = service::query();
            match result {
                Ok(()) => self.push_log(true, "Servicio actualizado"),
                Err(e) => self.push_log(false, e),
            }
        }
    }

    fn save(&mut self, key: &str) {
        if let Some(edit) = self.edits.get(key) {
            self.config.devices.insert(key.to_string(), edit.clone());
            match self.config.save() {
                Ok(()) => self.push_log(true, format!("Guardado: {} — el servicio lo forzará al arrancar", edit.name)),
                Err(e) => self.push_log(false, format!("No se pudo guardar {}: {e}", mk_core::config::config_path().display())),
            }
        }
    }

    fn revert(&mut self, key: &str) {
        let Some(snap) = self.devices.iter().find(|s| s.key == key).cloned() else { return };
        let cfg = initial_config(&self.config, &snap);
        self.edits.insert(key.to_string(), cfg.clone());
        let _ = self.worker.tx.send(Command::Resync { key: key.to_string() });
        let _ = self.worker.tx.send(Command::Apply { key: key.to_string(), config: cfg });
    }
}

fn initial_config(config: &Config, s: &Snapshot) -> DeviceConfig {
    if let Some(saved) = config.devices.get(&s.key) {
        return saved.clone();
    }
    let mut c = DeviceConfig::new(s.name.clone());
    c.software_control = s.status.onboard_mode == Some(OnboardMode::Host);
    c.dpi = s.status.dpi;
    c.report_rate_hz = s.status.report_rate_hz;
    c.brightness = s.status.brightness;
    c.wheel = s.status.wheel;
    c
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.pump();
        let ctx = ui.ctx().clone();
        self.debug_capture(&ctx);
        ctx.request_repaint_after(Duration::from_millis(50));
        widgets::backdrop(ui, ui.max_rect());
        self.chrome.begin_frame(&ctx);

        egui::Panel::top("titlebar").exact_size(crate::chrome::TITLE_H).frame(egui::Frame::NONE).show(ui, |ui| self.chrome.title_bar(ui));

        egui::Panel::left("sidebar").exact_size(300.0).frame(egui::Frame::NONE).show(ui, |ui| self.sidebar(ui));
        egui::Panel::bottom("footer").exact_size(30.0).frame(egui::Frame::NONE).show(ui, |ui| self.footer(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(off) = std::env::var("MKULTRA_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
                area = area.vertical_scroll_offset(off);
            }
            area.show(ui, |ui| {
                ui.add_space(18.0);
                egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 24, top: 0, bottom: 24 }).show(ui, |ui| self.main(ui));
            });
        });
        self.chrome.end_frame(&ctx);
        for (ok, text) in std::mem::take(&mut self.chrome.log) {
            self.push_log(ok, text);
        }
    }
}

impl App {
    /// Developer aid: `MKULTRA_SHOT=out.png [MKULTRA_SELECT=keyboard]` saves a
    /// capture of the window once devices are loaded, then exits.
    fn debug_capture(&mut self, ctx: &egui::Context) {
        let Some((path, requested)) = self.shot.clone() else { return };
        if requested || self.booted.elapsed() < Duration::from_secs(5) {
            return;
        }
        if let Ok(want) = std::env::var("MKULTRA_SELECT") {
            let kind = if want == "keyboard" { DeviceKind::Keyboard } else { DeviceKind::Mouse };
            if let Some(g) = want.strip_prefix("generic").and_then(|f| self.generic.iter().find(|g| g.configurable() && g.key.contains(f.trim_start_matches(':')))) {
                self.selected = Some(g.key.clone());
            } else if let Some(s) = self.devices.iter().find(|s| s.kind == kind) {
                self.selected = Some(s.key.clone());
            }
            if self.booted.elapsed() < Duration::from_secs(if std::env::var("MKULTRA_SELECT").is_ok_and(|v| v.starts_with("generic")) { 12 } else { 6 }) {
                return;
            }
        }
        self.shot = Some((path.clone(), true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, bytes) {
                let _ = buf.save(&path);
            }
            std::process::exit(0);
        })));
    }

    // ------------------------------------------------------------ sidebar
    fn sidebar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0.0, alpha(theme::BG, 0.75));
        p.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, alpha(CYAN, 0.18)));

        // Wordmark
        let t = ui.ctx().input(|i| i.time) as f32;
        let flicker = 0.85 + 0.15 * (t * 2.3).sin().abs();
        let top = rect.left_top() + vec2(24.0, 26.0);
        let r = widgets::glow_text(p, top, Align2::LEFT_TOP, "MK", theme::display(34.0), alpha(CYAN, flicker));
        widgets::glow_text(p, pos2(r.right() + 4.0, top.y), Align2::LEFT_TOP, "//", theme::display(34.0), MAGENTA);
        widgets::glow_text(p, pos2(r.right() + 34.0, top.y), Align2::LEFT_TOP, "ULTRA", theme::display(34.0), TEXT);
        p.text(top + vec2(2.0, 44.0), Align2::LEFT_TOP, "DEVICE CONTROL SYSTEM · UNIVERSAL", theme::mono(10.0), MUTED);

        ui.add_space(96.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.label(RichText::new("DISPOSITIVOS").font(theme::mono(11.0)).color(MUTED));
        });
        ui.add_space(4.0);

        let devices = self.devices.clone();
        for s in &devices {
            let selected = self.selected.as_deref() == Some(&s.key);
            let (r, resp) = ui.allocate_exact_size(vec2(rect.width(), 74.0), Sense::click());
            let card = r.shrink2(vec2(16.0, 4.0));
            let p = ui.painter();
            let accent = if s.kind == DeviceKind::Keyboard { MAGENTA } else { CYAN };
            let pts = widgets::chamfer(card, 10.0);
            if selected {
                p.add(egui::Shape::convex_polygon(pts.clone(), alpha(accent, 0.12), Stroke::NONE));
                widgets::glow_outline(p, &pts, accent, 0.8);
            } else {
                p.add(egui::Shape::convex_polygon(pts.clone(), if resp.hovered() { alpha(accent, 0.06) } else { alpha(theme::PANEL, 0.5) }, Stroke::new(1.0, alpha(accent, 0.18))));
            }
            let icon = egui::Rect::from_min_size(card.left_top() + vec2(12.0, 14.0), vec2(44.0, 44.0));
            widgets::device_icon(p, icon, s.kind == DeviceKind::Keyboard, if s.online { accent } else { MUTED });
            let short = short_name(&s.name);
            p.text(card.left_top() + vec2(66.0, 14.0), Align2::LEFT_TOP, short, theme::display(16.0), TEXT);
            let sub = format!("{} · {}", if s.via_receiver { "LIGHTSPEED" } else { "USB" }, if s.online { "EN LÍNEA" } else { "DORMIDO" });
            p.text(card.left_top() + vec2(66.0, 36.0), Align2::LEFT_TOP, sub, theme::mono(10.0), if s.online { GREEN } else { MUTED });
            if let Some(age) = self.arrived.get(&s.key).map(|t| t.elapsed().as_secs_f32()).filter(|a| *a < 30.0) {
                // Freshly connected: pulsing "NUEVO" tag for 30 s.
                let pulse = 0.55 + 0.45 * (age * 4.0).sin().abs();
                let tag = egui::Rect::from_min_size(card.left_bottom() + vec2(66.0, -18.0), vec2(46.0, 14.0));
                p.rect_filled(tag, 2.0, alpha(MAGENTA, 0.25 * pulse));
                p.rect_stroke(tag, 2.0, Stroke::new(1.0, alpha(MAGENTA, pulse)), egui::StrokeKind::Inside);
                p.text(tag.center(), Align2::CENTER_CENTER, "NUEVO", theme::mono(9.0), TEXT);
            }
            if let Some(b) = &s.status.battery {
                let txt = format!("{}%{}", b.percent, if b.charging { " ⚡" } else { "" });
                p.text(card.right_top() + vec2(-12.0, 14.0), Align2::RIGHT_TOP, txt, theme::mono(11.0), GREEN);
            }
            let dirty = self.config.devices.get(&s.key) != self.edits.get(&s.key);
            if dirty {
                p.circle_filled(card.right_bottom() + vec2(-14.0, -14.0), 3.5, AMBER);
            }
            if resp.clicked() {
                self.selected = Some(s.key.clone());
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        let generic = self.generic.clone();
        for g in &generic {
            let selected = self.selected.as_deref() == Some(&g.key);
            let (r, resp) = ui.allocate_exact_size(vec2(rect.width(), 74.0), Sense::click());
            let card = r.shrink2(vec2(16.0, 4.0));
            let p = ui.painter();
            let accent = if !g.configurable() { MUTED } else if g.kind == DeviceKind::Keyboard { MAGENTA } else { CYAN };
            let pts = widgets::chamfer(card, 10.0);
            if selected {
                p.add(egui::Shape::convex_polygon(pts.clone(), alpha(accent, 0.12), Stroke::NONE));
                widgets::glow_outline(p, &pts, accent, 0.8);
            } else {
                p.add(egui::Shape::convex_polygon(pts.clone(), if resp.hovered() { alpha(accent, 0.06) } else { alpha(theme::PANEL, 0.5) }, Stroke::new(1.0, alpha(accent, 0.18))));
            }
            let icon = egui::Rect::from_min_size(card.left_top() + vec2(12.0, 14.0), vec2(44.0, 44.0));
            widgets::device_icon(p, icon, g.kind == DeviceKind::Keyboard, accent);
            let status_name = self.generic_status.get(&g.key).and_then(|r| r.as_ref().ok()).and_then(|v| v["name"].as_str().map(String::from));
            let name = status_name.unwrap_or_else(|| g.name.clone());
            p.text(card.left_top() + vec2(66.0, 14.0), Align2::LEFT_TOP, short_name(&name), theme::display(16.0), TEXT);
            let sub = match &g.brand {
                Some(b) => format!("{} · OPENMOUSE", b.to_uppercase()),
                None => "SIN DRIVER · SOLO DETECTADO".to_string(),
            };
            p.text(card.left_top() + vec2(66.0, 36.0), Align2::LEFT_TOP, sub, theme::mono(10.0), if g.configurable() { GREEN } else { MUTED });
            if let Some(age) = self.arrived.get(&g.key).map(|t| t.elapsed().as_secs_f32()).filter(|a| *a < 30.0) {
                let pulse = 0.55 + 0.45 * (age * 4.0).sin().abs();
                let tag = egui::Rect::from_min_size(card.left_bottom() + vec2(66.0, -18.0), vec2(46.0, 14.0));
                p.rect_filled(tag, 2.0, alpha(MAGENTA, 0.25 * pulse));
                p.rect_stroke(tag, 2.0, Stroke::new(1.0, alpha(MAGENTA, pulse)), egui::StrokeKind::Inside);
                p.text(tag.center(), Align2::CENTER_CENTER, "NUEVO", theme::mono(9.0), TEXT);
            }
            let dirty = self.generic_edits.get(&g.key).is_some_and(|e| self.config.generic.get(&g.key) != Some(e));
            if dirty {
                p.circle_filled(card.right_bottom() + vec2(-14.0, -14.0), 3.5, AMBER);
            }
            if resp.clicked() {
                self.selected = Some(g.key.clone());
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        if devices.is_empty() && generic.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.label(RichText::new("Buscando ratones y teclados…").color(MUTED));
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            if widgets::chip(ui, "↻ REESCANEAR", false, CYAN) {
                let _ = self.worker.tx.send(Command::Rescan);
            }
        });

        // Service block pinned to the bottom
        let svc_h = 170.0;
        let svc_rect = egui::Rect::from_min_max(pos2(rect.left() + 16.0, rect.bottom() - svc_h - 12.0), pos2(rect.right() - 16.0, rect.bottom() - 12.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(svc_rect));
        self.service_card(&mut child);
    }

    fn service_card(&mut self, ui: &mut Ui) {
        let state = self.svc_state;
        let color = match state {
            SvcState::Running => GREEN,
            SvcState::NotInstalled => AMBER,
            SvcState::Stopped => RED,
            _ => CYAN,
        };
        widgets::panel(ui, "SVC", "SERVICIO DE ARRANQUE", color, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                let pulse = 0.5 + 0.5 * (ui.ctx().input(|i| i.time) as f32 * 3.0).sin();
                ui.painter().circle_filled(r.center(), 7.0, alpha(color, 0.2 * pulse));
                ui.painter().circle_filled(r.center(), 4.0, color);
                ui.label(RichText::new(state.label()).font(theme::mono(13.0)).color(color));
            });
            ui.label(RichText::new("Aplica tu perfil antes de iniciar sesión y al reconectar.").font(theme::body(12.0)).color(MUTED));
            if widgets::chip(ui, "¿QUÉ HACE?", false, CYAN) {
                self.chrome.open_service_info();
            }
            ui.horizontal(|ui| {
                let busy = self.svc_busy;
                let exe_ok = service::service_exe().is_some();
                match state {
                    SvcState::NotInstalled => {
                        if widgets::button(ui, if busy { "…" } else { "INSTALAR" }, GREEN, !busy && exe_ok).clicked() {
                            self.svc_busy = true;
                            service::run_elevated("install", self.svc_job.clone(), ui.ctx().clone());
                        }
                    }
                    SvcState::Running => {
                        if widgets::button(ui, "DETENER", AMBER, !busy).clicked() {
                            self.svc_busy = true;
                            service::run_elevated("stop", self.svc_job.clone(), ui.ctx().clone());
                        }
                        if widgets::button(ui, "QUITAR", RED, !busy).clicked() {
                            self.svc_busy = true;
                            service::run_elevated("uninstall", self.svc_job.clone(), ui.ctx().clone());
                        }
                    }
                    _ => {
                        if widgets::button(ui, "INICIAR", GREEN, !busy).clicked() {
                            self.svc_busy = true;
                            service::run_elevated("start", self.svc_job.clone(), ui.ctx().clone());
                        }
                        if widgets::button(ui, "QUITAR", RED, !busy).clicked() {
                            self.svc_busy = true;
                            service::run_elevated("uninstall", self.svc_job.clone(), ui.ctx().clone());
                        }
                    }
                }
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, 0.0, alpha(theme::BG, 0.85));
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, alpha(CYAN, 0.15)));
        let up = self.booted.elapsed().as_secs();
        p.text(rect.left_center() + vec2(16.0, 0.0), Align2::LEFT_CENTER, format!("SYS ▸ {:02}:{:02}  ·  {} DISP.", up / 60, up % 60, self.devices.len()), theme::mono(11.0), MUTED);
        if let Some((when, ok, text)) = self.log.front() {
            let fade = 1.0 - (when.elapsed().as_secs_f32() / 12.0).min(0.6);
            p.text(rect.right_center() - vec2(16.0, 0.0), Align2::RIGHT_CENTER, text, theme::mono(11.0), alpha(if *ok { GREEN } else { RED }, fade));
        }
    }

    // --------------------------------------------------------------- main
    fn main(&mut self, ui: &mut Ui) {
        let Some(key) = self.selected.clone() else {
            ui.add_space(120.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("SIN DISPOSITIVOS").font(theme::display(28.0)).color(MUTED));
                ui.label(RichText::new("Conecta un ratón o un teclado. Si usas el software de su marca (G HUB, Synapse…), ciérralo.").color(MUTED));
            });
            return;
        };
        if let Some(g) = self.generic.iter().find(|g| g.key == key).cloned() {
            self.generic_view(ui, &g);
            return;
        }
        let Some(snap) = self.devices.iter().find(|s| s.key == key).cloned() else { return };
        let Some(mut edit) = self.edits.get(&key).cloned() else { return };
        let before = edit.clone();

        self.header(ui, &snap, &edit);
        ui.add_space(12.0);
        match snap.kind {
            DeviceKind::Keyboard => self.keyboard_view(ui, &snap, &mut edit),
            _ => self.mouse_view(ui, &snap, &mut edit),
        }

        // The worker already switched it to onboard mode; keep the settings
        // (and what the service will enforce once saved) in line with that.
        if self.to_onboard.as_deref() == Some(key.as_str()) {
            self.to_onboard = None;
            edit.software_control = false;
        }
        if edit != before {
            let _ = self.worker.tx.send(Command::Apply { key: key.clone(), config: edit.clone() });
        }
        self.edits.insert(key, edit);
    }

    fn header(&mut self, ui: &mut Ui, s: &Snapshot, edit: &DeviceConfig) {
        let accent = if s.kind == DeviceKind::Keyboard { MAGENTA } else { CYAN };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(520.0, 40.0), Sense::hover());
                widgets::glow_text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &short_name(&s.name).to_uppercase(), theme::display(32.0), TEXT);
                let unit = s.key.split('#').nth(1).unwrap_or("");
                ui.label(
                    RichText::new(format!(
                        "{}  ·  PID {:04X}  ·  UNIT {}  ·  {}",
                        s.name,
                        s.product_id,
                        unit,
                        match s.status.onboard_mode {
                            Some(OnboardMode::Host) => "MODO SOFTWARE",
                            Some(OnboardMode::Onboard) => "MEMORIA INTERNA",
                            None => "—",
                        }
                    ))
                    .font(theme::mono(11.0))
                    .color(MUTED),
                );
                if !self.config.devices.contains_key(&s.key) {
                    ui.label(
                        RichText::new("▲ SIN GUARDAR: el servicio no aplicará nada a este dispositivo hasta que pulses GUARDAR Y FORZAR")
                            .font(theme::mono(11.0))
                            .color(AMBER),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dirty = self.config.devices.get(&s.key) != Some(edit);
                let key = s.key.clone();
                if widgets::button(ui, "GUARDAR Y FORZAR", accent, dirty).clicked() {
                    self.save(&key);
                }
                if widgets::button(ui, "DESCARTAR", MUTED, dirty).clicked() {
                    self.revert(&key);
                }
                if let Some(b) = &s.status.battery {
                    ui.add_space(12.0);
                    ui.label(RichText::new(format!("{}%", b.percent)).font(theme::mono(14.0)).color(TEXT));
                    widgets::battery(ui, b.percent, b.charging);
                }
            });
        });
        // Rule
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
        let p = ui.painter();
        p.line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, alpha(accent, 0.25)));
        p.line_segment([r.left_center(), r.left_center() + vec2(160.0, 0.0)], Stroke::new(2.0, accent));
    }

    fn onboard_section(&mut self, ui: &mut Ui, s: &Snapshot) {
        if !s.caps.onboard_profiles {
            return;
        }
        ui.add_space(14.0);
        let st = self.onboard.entry(s.key.clone()).or_default();
        let action = crate::onboard_ui::panel(ui, st, s.kind, &s.name, &s.caps.dpi_options, &s.caps.color_led_zones);
        let key = s.key.clone();
        let cmd = match action {
            Some(crate::onboard_ui::Action::Read) => Some(Command::ReadOnboard { key }),
            Some(crate::onboard_ui::Action::Write(profile)) => Some(Command::WriteProfile { key, profile }),
            Some(crate::onboard_ui::Action::RepairDirectory) => Some(Command::RepairDirectory { key }),
            Some(crate::onboard_ui::Action::Activate(sector)) => {
                self.to_onboard = Some(key.clone());
                Some(Command::SetCurrentProfile { key, sector })
            }
            None => None,
        };
        if let Some(cmd) = cmd {
            let _ = self.worker.tx.send(cmd);
        }
    }

    // -------------------------------------------------------------- mouse
    fn mouse_view(&mut self, ui: &mut Ui, s: &Snapshot, edit: &mut DeviceConfig) {
        let live = !s.caps.onboard_profiles || edit.software_control;
        let col_w = (ui.available_width() - 16.0) / 2.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(col_w);
                widgets::panel(ui, "01 //", "SENSOR", CYAN, |ui| {
                    ui.add_enabled_ui(live, |ui| {
                        let mut dpi = edit.dpi.or(s.status.dpi).unwrap_or(800);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
                        let col = if live { CYAN } else { MUTED };
                        let tr = widgets::glow_text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &format!("{dpi}"), theme::display(60.0), col);
                        ui.painter().text(pos2(tr.right() + 10.0, tr.bottom() - 14.0), Align2::LEFT_BOTTOM, "DPI", theme::mono(16.0), MUTED);
                        if widgets::slider_options(ui, &mut dpi, &s.caps.dpi_options, ui.available_width()) {
                            edit.dpi = Some(dpi);
                        }
                        ui.horizontal_wrapped(|ui| {
                            for preset in [400u16, 800, 1200, 1600, 3200, 6400] {
                                if s.caps.dpi_options.contains(&preset) && widgets::chip(ui, &preset.to_string(), dpi == preset, CYAN) {
                                    edit.dpi = Some(preset);
                                }
                            }
                        });
                    });
                    if !live {
                        ui.label(RichText::new("El ratón está usando su memoria interna: activa «Control por software» para ajustar en vivo.").color(AMBER).font(theme::body(12.0)));
                    }
                });
                ui.add_space(14.0);
                widgets::panel(ui, "02 //", "TASA DE SONDEO", CYAN, |ui| {
                    ui.add_enabled_ui(live, |ui| polling(ui, s, edit, CYAN));
                });
                ui.add_space(14.0);
                widgets::panel(ui, "03 //", "RUEDA", CYAN, |ui| {
                    if s.caps.hires_wheel {
                        let mut w = edit.wheel.or(s.status.wheel).unwrap_or(WheelMode { hires: false, inverted: false });
                        let mut ch = widgets::toggle(ui, &mut w.hires, "Alta resolución (scroll suave)", CYAN);
                        ch |= widgets::toggle(ui, &mut w.inverted, "Invertir dirección", CYAN);
                        if ch {
                            edit.wheel = Some(w);
                        }
                    } else {
                        ui.label(RichText::new("No disponible").color(MUTED));
                    }
                });
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                widgets::panel(ui, "04 //", "ILUMINACIÓN", MAGENTA, |ui| {
                    ui.add_enabled_ui(live, |ui| {
                        let zones = s.caps.color_led_zones.clone();
                        if zones.is_empty() {
                            ui.label(RichText::new("Sin zonas de luz").color(MUTED));
                        }
                        for zone in zones {
                            let mut effect = edit.zones.get(&zone.index).copied().unwrap_or_default();
                            if effect_editor(ui, &zone, &mut effect, &format!("m{}", zone.index)) {
                                edit.zones.insert(zone.index, effect);
                            }
                            ui.add_space(6.0);
                        }
                        if widgets::chip(ui, "SINCRONIZAR ZONAS", false, MAGENTA) {
                            if let Some(first) = edit.zones.values().next().copied() {
                                for z in &s.caps.color_led_zones {
                                    edit.zones.insert(z.index, first);
                                }
                            }
                        }
                    });
                });
                ui.add_space(14.0);
                widgets::panel(ui, "05 //", "MODO DE CONTROL", AMBER, |ui| control_panel(ui, s, edit));
                ui.add_space(14.0);
                diagnostics(ui, s, "06 //");
            });
        });
        self.onboard_section(ui, s);
    }

    // ----------------------------------------------------------- keyboard
    fn keyboard_view(&mut self, ui: &mut Ui, s: &Snapshot, edit: &mut DeviceConfig) {
        let layout = self.layouts.entry(s.key.clone()).or_insert_with(|| layout_for(&s.name)).clone();
        let mode = *self.kb_mode.entry(s.key.clone()).or_insert(if edit.clusters.is_empty() { KbMode::PerKey } else { KbMode::Effects });

        widgets::panel(ui, "01 //", "ILUMINACIÓN", MAGENTA, |ui| {
            let mut m = mode;
            ui.horizontal(|ui| {
                widgets::segmented(ui, &mut m, &[(KbMode::PerKey, "POR TECLA"), (KbMode::Effects, "EFECTOS")], MAGENTA);
                if m == KbMode::PerKey {
                    ui.add_space(16.0);
                    widgets::segmented(ui, &mut self.tool, &[(Tool::Brush, "✎ PINCEL"), (Tool::Picker, "◎ GOTERO")], CYAN);
                }
            });
            if m != mode {
                self.kb_mode.insert(s.key.clone(), m);
                match m {
                    KbMode::PerKey => {
                        edit.clusters.clear();
                        if edit.per_key.is_none() {
                            edit.per_key = Some(PerKey { base: Rgb::new(0, 229, 255), keys: Default::default() });
                        }
                    }
                    KbMode::Effects => {
                        edit.per_key = None;
                        if edit.clusters.is_empty() {
                            for z in &s.caps.rgb_clusters {
                                edit.clusters.insert(z.index, LightEffect::default());
                            }
                        }
                    }
                }
            }
            ui.add_space(6.0);
            match m {
                KbMode::PerKey => {
                    // Work on a copy: merely viewing must not write to the keyboard.
                    let mut pk_local = edit.per_key.clone().unwrap_or_else(|| PerKey { base: Rgb::new(0, 229, 255), keys: Default::default() });
                    let pk_before = pk_local.clone();
                    let pk = &mut pk_local;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("COLOR").font(theme::mono(11.0)).color(MUTED));
                        widgets::color_row(ui, &mut self.brush);
                    });
                    ui.horizontal_wrapped(|ui| {
                        if widgets::chip(ui, "RELLENAR TODO", false, CYAN) {
                            pk.base = Rgb::new(self.brush[0], self.brush[1], self.brush[2]);
                            pk.keys.clear();
                        }
                        ui.add_space(10.0);
                        ui.label(RichText::new("PRESETS").font(theme::mono(11.0)).color(MUTED));
                        if let Some(keys) = &layout {
                            for (id, label) in [("neon", "NEÓN"), ("synthwave", "SYNTHWAVE"), ("wasd", "WASD"), ("off", "APAGADO")] {
                                if widgets::chip(ui, label, false, MAGENTA) {
                                    *pk = keyboard::preset(id, keys);
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);
                    match &layout {
                        Some(keys) => {
                            keyboard::editor(ui, keys, pk, &mut self.brush, self.tool, &s.caps.per_key_zones);
                        }
                        None => {
                            ui.label(RichText::new("No hay mapa físico para este teclado; usa «Rellenar todo» o los efectos.").color(MUTED));
                        }
                    }
                    if pk_local != pk_before {
                        edit.per_key = Some(pk_local);
                    }
                }
                KbMode::Effects => {
                    for zone in s.caps.rgb_clusters.clone() {
                        let mut effect = edit.clusters.get(&zone.index).copied().unwrap_or_default();
                        if effect_editor(ui, &zone, &mut effect, &format!("k{}", zone.index)) {
                            edit.clusters.insert(zone.index, effect);
                        }
                        ui.add_space(6.0);
                    }
                }
            }
        });
        ui.add_space(14.0);

        let col_w = (ui.available_width() - 32.0) / 3.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(col_w);
                widgets::panel(ui, "02 //", "BRILLO", CYAN, |ui| {
                    if let Some((min, max)) = s.caps.brightness_range {
                        let mut v = edit.brightness.or(s.status.brightness).unwrap_or(max) as f32;
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
                        widgets::glow_text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &format!("{:.0}%", v / max as f32 * 100.0), theme::display(44.0), CYAN);
                        if widgets::slider(ui, &mut v, min as f32, max as f32, ui.available_width()) {
                            edit.brightness = Some(v.round() as u16);
                        }
                    } else {
                        ui.label(RichText::new("No disponible").color(MUTED));
                    }
                });
                ui.add_space(14.0);
                widgets::panel(ui, "03 //", "TASA DE SONDEO", CYAN, |ui| polling(ui, s, edit, CYAN));
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                widgets::panel(ui, "04 //", "TECLAS DESACTIVADAS", AMBER, |ui| {
                    if s.features.contains(&0x4522) {
                        ui.horizontal_wrapped(|ui| {
                            for (usage, label) in [(0xe3u8, "Win izq."), (0xe7, "Win der."), (0x65, "Menú"), (0x39, "Bloq Mayús"), (0x49, "Insert"), (0x46, "Impr Pant"), (0x47, "Bloq Despl")] {
                                let on = edit.disabled_keys.contains(&usage);
                                if widgets::chip(ui, label, on, RED) {
                                    if on {
                                        edit.disabled_keys.retain(|u| *u != usage);
                                    } else {
                                        edit.disabled_keys.push(usage);
                                    }
                                }
                            }
                        });
                        ui.label(RichText::new("Las teclas marcadas no hacen nada. El servicio lo vuelve a aplicar al arrancar y al reconectar.").font(theme::body(12.0)).color(MUTED));
                    } else {
                        ui.label(RichText::new("No disponible").color(MUTED));
                    }
                });
                ui.add_space(14.0);
                widgets::panel(ui, "05 //", "CONTROL", AMBER, |ui| control_panel(ui, s, edit));
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                diagnostics(ui, s, "06 //");
            });
        });
        self.onboard_section(ui, s);
        if s.caps.gkeys.is_some() {
            ui.add_space(14.0);
            let saved = self.config.devices.get(&s.key).map(|c| c.macros == edit.macros).unwrap_or(false);
            if let Some((ok, text)) = crate::macro_ui::panel(ui, &mut self.macro_ui, edit, s.caps.gkeys.unwrap_or(5), saved) {
                self.push_log(ok, text);
            }
        }
    }
}

fn polling(ui: &mut Ui, s: &Snapshot, edit: &mut DeviceConfig, color: Color32) {
    if s.caps.report_rates_hz.is_empty() {
        ui.label(RichText::new("No disponible").color(MUTED));
        return;
    }
    let mut hz = edit.report_rate_hz.or(s.status.report_rate_hz).unwrap_or(1000);
    let labels: Vec<(u16, String)> = s.caps.report_rates_hz.iter().map(|h| (*h, format!("{h} Hz"))).collect();
    let items: Vec<(u16, &str)> = labels.iter().map(|(h, l)| (*h, l.as_str())).collect();
    if widgets::segmented(ui, &mut hz, &items, color) {
        edit.report_rate_hz = Some(hz);
    }
    ui.label(RichText::new(format!("Latencia de informe: {:.1} ms", 1000.0 / hz as f32)).font(theme::mono(11.0)).color(MUTED));
}

fn control_panel(ui: &mut Ui, s: &Snapshot, edit: &mut DeviceConfig) {
    widgets::toggle(ui, &mut edit.enforce, "Forzar esta configuración al arrancar", GREEN);
    if s.kind == DeviceKind::Mouse && s.caps.onboard_profiles {
        widgets::toggle(ui, &mut edit.software_control, "Control por software (modo host)", AMBER);
        ui.label(
            RichText::new(if edit.software_control {
                "MKUltra manda DPI, sondeo y luces en vivo. Los botones de DPI del ratón dejan de cambiar perfiles internos."
            } else {
                "El ratón usa su memoria interna (perfiles y botones DPI de fábrica). Edición de perfiles internos: fase 2."
            })
            .font(theme::body(12.0))
            .color(MUTED),
        );
    }
}

fn diagnostics(ui: &mut Ui, s: &Snapshot, tag: &str) {
    widgets::panel(ui, tag, "DIAGNÓSTICO HID++", theme::DIM, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for f in &s.features {
                let name = feature_name(*f);
                let txt = format!("{f:04X}");
                let resp = ui.label(RichText::new(txt).font(theme::mono(11.0)).color(if name.is_empty() { MUTED } else { CYAN }));
                if !name.is_empty() {
                    resp.on_hover_text(name);
                }
            }
        });
    });
}

/// Effect selector for one 0x8070/0x8071 zone. Returns true on change.
pub(crate) fn effect_editor(ui: &mut Ui, zone: &LedZone, effect: &mut LightEffect, id: &str) -> bool {
    let mut changed = false;
    ui.push_id(id, |ui| {
        ui.label(RichText::new(zone.name().to_uppercase()).font(theme::mono(11.0)).color(MUTED));
        let color = effect.color().unwrap_or(Rgb::new(0, 229, 255));
        let period = effect.period().unwrap_or(5000);
        let options: Vec<LightEffect> = LightEffect::catalogue(color, period).into_iter().filter(|e| zone.supports(e)).collect();
        let mut current = std::mem::discriminant(effect);
        let items: Vec<(std::mem::Discriminant<LightEffect>, &str)> = options.iter().map(|e| (std::mem::discriminant(e), e.label())).collect();
        if widgets::segmented(ui, &mut current, &items, MAGENTA) {
            if let Some(e) = options.iter().find(|e| std::mem::discriminant(*e) == current) {
                *effect = *e;
                changed = true;
            }
        }
        if let Some(c) = effect.color() {
            let mut rgb = [c.r, c.g, c.b];
            if widgets::color_row(ui, &mut rgb) {
                let n = Rgb::new(rgb[0], rgb[1], rgb[2]);
                match effect {
                    LightEffect::Static { color } | LightEffect::Breathing { color, .. } => *color = n,
                    _ => {}
                }
                changed = true;
            }
        }
        if let Some(p) = effect.period() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("VELOCIDAD").font(theme::mono(11.0)).color(MUTED));
                // Every animated effect: left = slow (2.0 s), right = fast
                // (1.0 s), in 0.1 s steps. A stored value outside that range
                // is shown clamped but only rewritten when the user moves the
                // slider: viewing never writes to a device.
                let (slow, fast, step) = (2000.0, 1000.0, 100.0);
                let mut speed = slow - (p as f32).clamp(fast, slow);
                if widgets::slider(ui, &mut speed, 0.0, slow - fast, 220.0) {
                    let np = (((slow - speed) / step).round() * step).clamp(fast, slow) as u16;
                    match effect {
                        LightEffect::Breathing { period_ms, .. } | LightEffect::Cycle { period_ms, .. } | LightEffect::Wave { period_ms, .. } => {
                            *period_ms = np
                        }
                        _ => {}
                    }
                    changed = true;
                }
                ui.label(RichText::new(format!("{:.1} s", (p as f32).clamp(1000.0, 2000.0) / 1000.0)).font(theme::mono(11.0)).color(MUTED));
            });
        }
        if let LightEffect::Wave { direction, .. } = effect {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("DIRECCIÓN").font(theme::mono(11.0)).color(MUTED));
                for (d, label) in mk_core::lighting::WAVE_DIRECTIONS {
                    if widgets::chip(ui, label, *direction == d, MAGENTA) && *direction != d {
                        *direction = d;
                        changed = true;
                    }
                }
            });
        }
    });
    changed
}

fn short_name(name: &str) -> String {
    name.replace(" Wireless Gaming Mouse", "")
        .replace(" RGB MECHANICAL GAMING KEYBOARD", "")
        .replace(" Gaming Mouse", "")
        .trim()
        .to_string()
}
