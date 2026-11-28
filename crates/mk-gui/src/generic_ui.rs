// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! View for mice and keyboards of any brand, driven by their OpenMouse driver.
//! The panels are built from what the driver reports (`readStatus()`) and
//! the setters it has: a control only appears when the device supports it.

use egui::{pos2, vec2, Align2, RichText, Sense, Ui};
use mk_core::config::GenericConfig;
use mk_core::hidpp::DeviceKind;
use serde_json::{json, Value};

use super::App;
use crate::theme::{self, AMBER, CYAN, GREEN, MAGENTA, MUTED, RED, TEXT};
use crate::widgets;
use crate::worker::{Command, GenericSnap};

const DEFAULT_DPI_PRESETS: [u16; 6] = [400, 800, 1200, 1600, 3200, 6400];

impl App {
    pub(super) fn generic_view(&mut self, ui: &mut Ui, g: &GenericSnap) {
        let key = g.key.clone();
        let status = self.generic_status.get(&key).cloned();
        let saved = self.config.generic.get(&key).cloned();
        let mut edit = self.generic_edits.get(&key).cloned().or(saved.clone()).unwrap_or_else(|| GenericConfig::new(g.name.clone()));
        let before = edit.clone();
        let st: Value = match &status {
            Some(Ok(v)) => v.clone(),
            _ => Value::Null,
        };
        let accent = if g.kind == DeviceKind::Keyboard { MAGENTA } else { CYAN };

        // Header
        let display_name = st["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&g.name).to_string();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(560.0, 40.0), Sense::hover());
                widgets::glow_text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &display_name.to_uppercase(), theme::display(30.0), TEXT);
                let brand = g.brand.clone().unwrap_or_else(|| "SIN DRIVER".into());
                let maker = if g.manufacturer.is_empty() { String::new() } else { format!("{}  ·  ", g.manufacturer) };
                ui.label(
                    RichText::new(format!("{maker}{:04X}:{:04X}  ·  DRIVER OPENMOUSE: {}", g.vendor_id, g.product_id, brand.to_uppercase()))
                        .font(theme::mono(11.0))
                        .color(MUTED),
                );
                if g.configurable() && saved.is_none() {
                    ui.label(
                        RichText::new("▲ SIN GUARDAR: el servicio no aplicará nada a este dispositivo hasta que pulses GUARDAR Y FORZAR")
                            .font(theme::mono(11.0))
                            .color(AMBER),
                    );
                }
            });
            if g.configurable() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let dirty = saved.as_ref() != Some(&edit);
                    if widgets::button(ui, "GUARDAR Y FORZAR", accent, dirty).clicked() {
                        self.config.generic.insert(key.clone(), edit.clone());
                        match self.config.save() {
                            Ok(()) => self.push_log(true, format!("Guardado: {display_name} — el servicio lo forzará al arrancar")),
                            Err(e) => self.push_log(false, format!("No se pudo guardar: {e}")),
                        }
                    }
                    if widgets::button(ui, "DESCARTAR", MUTED, dirty).clicked() {
                        let restore = saved.clone().unwrap_or_else(|| GenericConfig::new(g.name.clone()));
                        for c in &restore.calls {
                            let _ = self.worker.tx.send(Command::GenericCall { key: key.clone(), method: c.method.clone(), args: c.args.clone() });
                        }
                        edit = restore;
                    }
                    if let Some(p) = st["batteryPercent"].as_u64() {
                        ui.add_space(12.0);
                        ui.label(RichText::new(format!("{p}%")).font(theme::mono(14.0)).color(TEXT));
                        widgets::battery(ui, p.min(100) as u8, st["batteryState"].as_str().is_some_and(|s| s.starts_with("Charging")));
                    }
                });
            }
        });
        ui.add_space(12.0);

        if !g.configurable() {
            widgets::panel(ui, "--", "DETECTADO SIN DRIVER", AMBER, |ui| {
                ui.label(
                    RichText::new(
                        "Windows lo reconoce como ratón o teclado y funciona con normalidad, pero ninguno de los drivers de OpenMouse \
                         incluidos sabe configurar este modelo (DPI, luces, sondeo…). Cada marca usa su propio protocolo y OpenMouse \
                         solo cubre los modelos que alguien ha analizado.",
                    )
                    .font(theme::body(14.0))
                    .color(TEXT),
                );
                ui.label(RichText::new(format!("Identificador USB: {:04X}:{:04X}", g.vendor_id, g.product_id)).font(theme::mono(12.0)).color(MUTED));
            });
            return;
        }

        match &status {
            None => {
                ui.label(RichText::new("Conectando con el driver…").color(MUTED));
                return;
            }
            Some(Err(e)) => {
                widgets::panel(ui, "!!", "EL DRIVER NO RESPONDE", RED, |ui| {
                    ui.label(RichText::new(e).font(theme::mono(12.0)).color(RED));
                    if widgets::chip(ui, "↻ REINTENTAR", false, CYAN) {
                        let _ = self.worker.tx.send(Command::GenericRefresh { key: key.clone() });
                    }
                });
                return;
            }
            Some(Ok(_)) => {}
        }

        let call = |edit: &mut GenericConfig, method: &str, args: Value| {
            edit.set(method, args.clone());
            let _ = self.worker.tx.send(Command::GenericCall { key: key.clone(), method: method.to_string(), args });
        };

        let col_w = (ui.available_width() - 16.0) / 2.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(col_w);
                let mut n = 1;
                // ---------------------------------------------------- DPI
                if g.has("setDpi") && st["dpi"].is_number() {
                    widgets::panel(ui, &format!("{n:02} //"), "SENSOR", accent, |ui| {
                        let current = edit.get("setDpi").and_then(|a| a[0].as_u64()).or(st["dpi"].as_u64()).unwrap_or(800) as u16;
                        let mut dpi = current;
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::hover());
                        let tr = widgets::glow_text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &format!("{dpi}"), theme::display(60.0), accent);
                        ui.painter().text(pos2(tr.right() + 10.0, tr.bottom() - 14.0), Align2::LEFT_BOTTOM, "DPI", theme::mono(16.0), MUTED);
                        let options = dpi_options(g, &st);
                        if widgets::slider_options(ui, &mut dpi, &options, ui.available_width()) && dpi != current {
                            call(&mut edit, "setDpi", json!([dpi]));
                        }
                        ui.horizontal_wrapped(|ui| {
                            for preset in DEFAULT_DPI_PRESETS {
                                if options.contains(&preset) && widgets::chip(ui, &preset.to_string(), dpi == preset, accent) && preset != current {
                                    call(&mut edit, "setDpi", json!([preset]));
                                }
                            }
                        });
                        // Stages the mouse cycles through with its DPI button.
                        if let (Some(stages), true) = (st["dpiStages"].as_array(), g.has("setActiveDpiStage")) {
                            ui.add_space(6.0);
                            ui.label(RichText::new("NIVELES DEL BOTÓN DPI").font(theme::mono(11.0)).color(MUTED));
                            let active = edit.get("setActiveDpiStage").and_then(|a| a[0].as_u64()).or(st["activeDpiStage"].as_u64());
                            ui.horizontal_wrapped(|ui| {
                                for (i, v) in stages.iter().enumerate() {
                                    let label = format!("{} · {}", i + 1, v.as_u64().unwrap_or(0));
                                    if widgets::chip(ui, &label, active == Some(i as u64), accent) {
                                        call(&mut edit, "setActiveDpiStage", json!([i]));
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(14.0);
                    n += 1;
                }
                // ------------------------------------------------ polling
                if g.has("setPollingRate") {
                    let rates: Vec<u64> = st["supportedPollingRates"].as_array().map(|a| a.iter().filter_map(|v| v.as_u64()).collect()).unwrap_or_default();
                    if !rates.is_empty() {
                        widgets::panel(ui, &format!("{n:02} //"), "TASA DE SONDEO", accent, |ui| {
                            let mut hz = edit.get("setPollingRate").and_then(|a| a[0].as_u64()).or(st["pollingRateHz"].as_u64()).unwrap_or(0);
                            let items: Vec<(u64, String)> = rates.iter().map(|r| (*r, if *r >= 1000 { format!("{} kHz", *r as f32 / 1000.0) } else { format!("{r} Hz") })).collect();
                            let refs: Vec<(u64, &str)> = items.iter().map(|(v, l)| (*v, l.as_str())).collect();
                            if widgets::segmented(ui, &mut hz, &refs, accent) {
                                call(&mut edit, "setPollingRate", json!([hz]));
                            }
                        });
                        ui.add_space(14.0);
                        n += 1;
                    }
                }
                // ------------------------------------------- sensor extras
                let lods: Vec<String> = st["supportedLiftOffDistances"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                let toggles: Vec<(&str, &str, &str)> = [
                    ("angleSnapping", "setAngleSnapping", "Corrección de ángulo (angle snapping)"),
                    ("motionSync", "setMotionSync", "Motion Sync"),
                    ("rippleControl", "setRippleControl", "Control de ondulación (ripple control)"),
                ]
                .into_iter()
                .filter(|(field, setter, _)| st[*field].is_boolean() && g.has(setter))
                .collect();
                let debounce = st["debounceMs"].as_u64().filter(|_| g.has("setDebounceTime"));
                if (!lods.is_empty() && g.has("setLiftOffDistance")) || !toggles.is_empty() || debounce.is_some() {
                    widgets::panel(ui, &format!("{n:02} //"), "AJUSTES DEL SENSOR", accent, |ui| {
                        if !lods.is_empty() && g.has("setLiftOffDistance") {
                            ui.label(RichText::new("ALTURA DE LEVANTAMIENTO (LOD)").font(theme::mono(11.0)).color(MUTED));
                            let mut lod = edit.get("setLiftOffDistance").and_then(|a| a[0].as_str().map(String::from)).or(st["liftOffDistance"].as_str().map(String::from)).unwrap_or_default();
                            let labels: Vec<(String, String)> = lods.iter().map(|l| (l.clone(), lod_label(l))).collect();
                            let refs: Vec<(String, &str)> = labels.iter().map(|(v, l)| (v.clone(), l.as_str())).collect();
                            if widgets::segmented(ui, &mut lod, &refs, accent) {
                                call(&mut edit, "setLiftOffDistance", json!([lod]));
                            }
                        }
                        for (field, setter, label) in &toggles {
                            let mut on = edit.get(setter).and_then(|a| a[0].as_bool()).or(st[*field].as_bool()).unwrap_or(false);
                            if widgets::toggle(ui, &mut on, label, accent) {
                                call(&mut edit, setter, json!([on]));
                            }
                        }
                        if let Some(ms) = debounce {
                            ui.label(RichText::new("ANTIRREBOTE DE CLIC").font(theme::mono(11.0)).color(MUTED));
                            let mut v = edit.get("setDebounceTime").and_then(|a| a[0].as_u64()).unwrap_or(ms) as u16;
                            let options: Vec<u16> = (0..=20).collect();
                            ui.horizontal(|ui| {
                                if widgets::slider_options(ui, &mut v, &options, 220.0) {
                                    call(&mut edit, "setDebounceTime", json!([v]));
                                }
                                ui.label(RichText::new(format!("{v} ms")).font(theme::mono(13.0)).color(TEXT));
                            });
                        }
                    });
                    ui.add_space(14.0);
                }
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                widgets::panel(ui, "--", "SERVICIO", AMBER, |ui| {
                    widgets::toggle(ui, &mut edit.enforce, "Forzar esta configuración al arrancar y al reconectar", GREEN);
                    ui.label(
                        RichText::new("Al guardar, el servicio vuelve a enviar estos ajustes cada vez que el dispositivo se conecta.")
                            .font(theme::body(12.0))
                            .color(MUTED),
                    );
                    if !edit.calls.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("AJUSTES QUE SE GUARDAN").font(theme::mono(11.0)).color(MUTED));
                        for c in &edit.calls {
                            ui.label(RichText::new(format!("▸ {}({})", c.method, crate::app::args_text(&c.args))).font(theme::mono(11.5)).color(TEXT));
                        }
                    }
                });
                ui.add_space(14.0);
                widgets::panel(ui, "--", "ESTADO", accent, |ui| {
                    let mut row = |k: &str, v: String| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(k).font(theme::mono(11.0)).color(MUTED));
                            ui.label(RichText::new(v).font(theme::mono(12.0)).color(TEXT));
                        });
                    };
                    if let Some(c) = st["connectionType"].as_str() {
                        row("CONEXIÓN", conn_label(c).into());
                    }
                    if let Some(b) = st["batteryPercent"].as_u64() {
                        row("BATERÍA", format!("{b}% · {}", st["batteryState"].as_str().unwrap_or("")));
                    }
                    if let Some(f) = st["firmware"].as_str() {
                        row("FIRMWARE", f.into());
                    } else if let Some(a) = st["firmware"].as_array() {
                        row("FIRMWARE", a.iter().filter_map(|x| x.as_str()).map(str::trim).collect::<Vec<_>>().join(" · "));
                    }
                    if let Some(m) = st["deviceMode"].as_str() {
                        row("MODO", if m == "Onboard" { "Memoria interna".into() } else if m == "Host" { "Software".into() } else { m.into() });
                    }
                    if let Some(note) = st["ui"]["statusNote"].as_str() {
                        ui.label(RichText::new(note).font(theme::body(12.0)).color(MUTED));
                    }
                    let setters = g.methods.iter().filter(|m| m.starts_with("set")).count();
                    ui.label(RichText::new(format!("Driver OpenMouse «{}» · {setters} ajustes disponibles", g.brand.clone().unwrap_or_default())).font(theme::mono(11.0)).color(MUTED));
                });
            });
        });

        if edit != before {
            self.generic_edits.insert(key, edit);
        }
    }
}

fn dpi_options(g: &GenericSnap, st: &Value) -> Vec<u16> {
    if !g.dpi_options.is_empty() {
        return g.dpi_options.iter().filter_map(|v| u16::try_from(*v).ok()).collect();
    }
    let ed = &st["ui"]["dpiStageEditor"];
    let (min, max, step) = (
        ed["minDpi"].as_u64().unwrap_or(100),
        ed["maxDpi"].as_u64().unwrap_or(26000),
        ed["stepDpi"].as_u64().unwrap_or(50).max(1),
    );
    (min..=max.min(u16::MAX as u64)).step_by(step as usize).map(|v| v as u16).collect()
}

fn lod_label(v: &str) -> String {
    match v {
        "Low" => "BAJA".into(),
        "Medium" => "MEDIA".into(),
        "High" => "ALTA".into(),
        other => other.to_uppercase(),
    }
}

fn conn_label(c: &str) -> &str {
    match c {
        "Wired" => "Cable",
        "Wireless" => "Inalámbrica",
        other => other,
    }
}
