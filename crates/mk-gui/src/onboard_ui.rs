// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Onboard memory editor: profiles stored in the device's flash.

use std::collections::HashMap;

use egui::{vec2, Align2, RichText, Sense, Ui};
use mk_core::hidpp::{DeviceKind, LedZone};
use mk_core::keys::{CONSUMER, KEYS, MODIFIERS};
use mk_core::onboard::{Binding, LedRecord, OnboardSnapshot, ProfileV1, Special};

use crate::theme::{self, alpha, AMBER, CYAN, GREEN, MAGENTA, MUTED, RED, TEXT};
use crate::widgets;

#[derive(Default)]
pub struct OnboardState {
    pub snap: Option<OnboardSnapshot>,
    pub error: Option<String>,
    pub requested: bool,
    pub selected: Option<u16>,
    pub edits: HashMap<u16, ProfileV1>,
    pub gshift_layer: bool,
    pub confirm_write: bool,
    pub confirm_repair: bool,
}

impl OnboardState {
    pub fn set_snapshot(&mut self, r: Result<OnboardSnapshot, String>) {
        match r {
            Ok(s) => {
                // Edits are rebuilt from what the device now holds.
                self.edits = s.profiles.iter().map(|p| (p.sector, p.clone())).collect();
                if self.selected.is_none_or(|sel| !s.profiles.iter().any(|p| p.sector == sel)) {
                    self.selected = s.profiles.iter().find(|p| p.sector == s.current).or(s.profiles.first()).map(|p| p.sector);
                }
                self.snap = Some(s);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        self.confirm_write = false;
    }
}

pub enum Action {
    Read,
    Write(ProfileV1),
    Activate(u16),
    RepairDirectory,
}

fn button_names(kind: DeviceKind, name: &str, count: usize) -> Vec<String> {
    let upper = name.to_uppercase();
    let known: Vec<&str> = if kind == DeviceKind::Keyboard {
        vec!["G1", "G2", "G3", "G4", "G5", "M1", "M2", "M3"]
    } else if upper.contains("G502") {
        vec![
            "Clic izquierdo",
            "Clic derecho",
            "Clic de rueda",
            "G4 · lateral atrás",
            "G5 · lateral adelante",
            "G6 · gatillo sniper",
            "G7 · junto al clic izq. (atrás)",
            "G8 · junto al clic izq. (delante)",
            "G9 · tras la rueda",
            "Rueda inclinada →",
            "Rueda inclinada ←",
        ]
    } else {
        vec!["Clic izquierdo", "Clic derecho", "Clic de rueda", "Atrás", "Adelante"]
    };
    (0..count).map(|i| known.get(i).map(|s| s.to_string()).unwrap_or_else(|| format!("Botón {}", i + 1))).collect()
}

pub fn panel(ui: &mut Ui, st: &mut OnboardState, kind: DeviceKind, dev_name: &str, dpi_options: &[u16], led_zones: &[LedZone]) -> Option<Action> {
    let mut action = None;
    let accent = if kind == DeviceKind::Keyboard { AMBER } else { CYAN };
    let title = if kind == DeviceKind::Keyboard { "TECLAS G · PERFILES M1–M3 (MEMORIA INTERNA)" } else { "MEMORIA INTERNA · PERFILES" };
    widgets::panel(ui, "07 //", title, accent, |ui| {
        if !st.requested {
            st.requested = true;
            action = Some(Action::Read);
        }
        if let Some(e) = &st.error {
            ui.label(RichText::new(format!("Error leyendo la memoria: {e}")).color(RED));
        }
        let Some(snap) = st.snap.clone() else {
            ui.label(RichText::new("Leyendo memoria interna…").color(MUTED));
            return;
        };
        if !snap.directory_ok {
            ui.label(
                RichText::new(
                    "⚠ El directorio de perfiles está dañado (no pasa su CRC). Mientras siga así, el dispositivo ignora sus \
                     perfiles guardados, arranca con el de fábrica y no deja activar ninguno.",
                )
                .font(theme::body(13.0))
                .color(AMBER),
            );
            ui.horizontal(|ui| {
                if !st.confirm_repair {
                    if widgets::button(ui, "REPARAR DIRECTORIO…", AMBER, snap.writable).clicked() {
                        st.confirm_repair = true;
                    }
                } else {
                    ui.label(
                        RichText::new("Se guarda una copia y se reescribe solo el directorio, con las mismas entradas.")
                            .font(theme::body(12.0))
                            .color(MUTED),
                    );
                    if widgets::button(ui, "CONFIRMAR", AMBER, true).clicked() {
                        st.confirm_repair = false;
                        action = Some(Action::RepairDirectory);
                    }
                    if widgets::button(ui, "CANCELAR", MUTED, true).clicked() {
                        st.confirm_repair = false;
                    }
                }
            });
            ui.add_space(6.0);
        }
        if snap.profiles.is_empty() {
            ui.label(RichText::new(format!("Formato de perfil {} no soportado todavía (solo lectura de bajo nivel).", snap.info.format)).color(MUTED));
            return;
        }

        // Profile selector + actions
        let mut sel = st.selected.unwrap_or(snap.profiles[0].sector);
        ui.horizontal(|ui| {
            let labels: Vec<(u16, String)> = snap
                .profiles
                .iter()
                .map(|p| {
                    let base = if kind == DeviceKind::Keyboard { format!("M{}", p.sector) } else { format!("P{}", p.sector) };
                    let mark = if p.sector == snap.current { " ▶" } else if !p.enabled { " ·" } else { "" };
                    (p.sector, format!("{base}{mark}"))
                })
                .collect();
            let items: Vec<(u16, &str)> = labels.iter().map(|(s, l)| (*s, l.as_str())).collect();
            widgets::segmented(ui, &mut sel, &items, accent);
            ui.add_space(12.0);
            if widgets::chip(ui, "↻ RELEER", false, CYAN) {
                action = Some(Action::Read);
            }
            let enabled = snap.profiles.iter().any(|p| p.sector == sel && p.enabled);
            if sel != snap.current && enabled && widgets::chip(ui, "▶ ACTIVAR", false, GREEN) {
                action = Some(Action::Activate(sel));
            }
            if !enabled {
                ui.label(RichText::new("Perfil deshabilitado: el dispositivo no puede usarlo").font(theme::mono(11.0)).color(MUTED));
            }
        });
        st.selected = Some(sel);
        let Some(orig) = snap.profiles.iter().find(|p| p.sector == sel).cloned() else { return };
        let edit = st.edits.entry(sel).or_insert_with(|| orig.clone());

        let info = format!(
            "Formato {} · {} botones · sector {} · {}{}",
            snap.info.format,
            snap.info.button_count,
            sel,
            if orig.enabled { "habilitado" } else { "deshabilitado" },
            if orig.crc_ok { "" } else { " · ⚠ CRC inválido" }
        );
        ui.label(RichText::new(info).font(theme::mono(11.0)).color(MUTED));
        if snap.current == 0 && kind == DeviceKind::Mouse {
            ui.label(RichText::new("El ratón está en modo software: estos perfiles se usan cuando vuelve a memoria interna.").font(theme::body(12.0)).color(AMBER));
        }
        ui.add_space(6.0);

        let col_w = if kind == DeviceKind::Mouse { (ui.available_width() - 20.0) / 2.0 } else { ui.available_width() };
        ui.horizontal_top(|ui| {
            // Left column: performance (mice) / name
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("NOMBRE").font(theme::mono(11.0)).color(MUTED));
                    ui.add(egui::TextEdit::singleline(&mut edit.name).desired_width(220.0).char_limit(23));
                });
                if kind == DeviceKind::Mouse && edit.dpi.iter().any(|d| *d != 0) {
                    ui.add_space(6.0);
                    ui.label(RichText::new("NIVELES DE DPI").font(theme::mono(11.0)).color(MUTED));
                    for i in 0..5 {
                        ui.horizontal(|ui| {
                            let used = edit.dpi[i] != 0;
                            let is_def = edit.default_dpi as usize == i;
                            let is_shift = edit.shift_dpi as usize == i;
                            ui.label(RichText::new(format!("{}", i + 1)).font(theme::mono(13.0)).color(if used { TEXT } else { MUTED }));
                            if used {
                                let mut v = edit.dpi[i];
                                if widgets::slider_options(ui, &mut v, dpi_options, (col_w - 260.0).max(120.0)) {
                                    edit.dpi[i] = v;
                                }
                                ui.label(RichText::new(format!("{:>5}", edit.dpi[i])).font(theme::mono(13.0)).color(CYAN));
                                if widgets::chip(ui, "DEF", is_def, GREEN) {
                                    edit.default_dpi = i as u8;
                                }
                                if widgets::chip(ui, "SHIFT", is_shift, MAGENTA) {
                                    edit.shift_dpi = i as u8;
                                }
                                if !is_def && !is_shift && edit.dpi_slots() > 1 && widgets::chip(ui, "✕", false, RED) {
                                    edit.dpi[i] = 0;
                                }
                            } else if widgets::chip(ui, "+ AÑADIR NIVEL", false, CYAN) {
                                edit.dpi[i] = 800;
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("SONDEO").font(theme::mono(11.0)).color(MUTED));
                        widgets::segmented(ui, &mut edit.report_rate_hz, &[(125, "125"), (250, "250"), (500, "500"), (1000, "1000 Hz")], CYAN);
                    });
                    widgets::toggle(ui, &mut edit.angle_snapping, "Corrección de ángulo", CYAN);
                }
                if kind == DeviceKind::Mouse && !led_zones.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new("LUCES DEL PERFIL").font(theme::mono(11.0)).color(MUTED));
                    for (i, zone) in led_zones.iter().enumerate().take(2) {
                        let mut eff = edit.leds[i].effect().unwrap_or_default();
                        if crate::app::effect_editor(ui, zone, &mut eff, &format!("ob-led{i}")) {
                            edit.leds[i] = LedRecord::from_effect(&eff);
                        }
                    }
                }
            });
            if kind == DeviceKind::Mouse {
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    bindings(ui, &mut st.gshift_layer, edit, kind, dev_name, sel, accent, 190.0);
                });
            }
        });
        if kind == DeviceKind::Keyboard {
            ui.add_space(8.0);
            bindings(ui, &mut st.gshift_layer, edit, kind, dev_name, sel, accent, 60.0);
        }

        // Write bar
        ui.add_space(10.0);
        let bytes = edit.encode();
        let dirty = bytes != orig.raw;
        ui.horizontal(|ui| {
            if !snap.writable {
                ui.label(RichText::new("Este formato aún no es escribible desde MKUltra (solo lectura).").color(MUTED));
                return;
            }
            let changed = (0..bytes.len()).filter(|i| bytes[*i] != orig.raw[*i]).count();
            if st.confirm_write {
                ui.label(RichText::new(format!("Se escribirán {changed} bytes en la flash del dispositivo (con copia de seguridad previa). ¿Seguro?")).color(AMBER));
                if widgets::button(ui, "SÍ, ESCRIBIR", AMBER, true).clicked() {
                    action = Some(Action::Write(edit.clone()));
                    st.confirm_write = false;
                }
                if widgets::button(ui, "CANCELAR", MUTED, true).clicked() {
                    st.confirm_write = false;
                }
            } else {
                if widgets::button(ui, "⚡ ESCRIBIR EN MEMORIA INTERNA", accent, dirty).clicked() {
                    st.confirm_write = true;
                }
                if widgets::button(ui, "DESHACER", MUTED, dirty).clicked() {
                    *edit = orig.clone();
                }
                ui.label(
                    RichText::new(if dirty { format!("{changed} bytes modificados sin grabar") } else { "Sin cambios".into() })
                        .font(theme::mono(11.0))
                        .color(if dirty { AMBER } else { MUTED }),
                );
            }
        });
        ui.label(
            RichText::new("Lo que se graba aquí lo ejecuta el propio dispositivo: funciona sin MKUltra, antes de iniciar sesión y en otros PCs.")
                .font(theme::body(12.0))
                .color(alpha(MUTED, 0.9)),
        );
    });
    action
}

#[allow(clippy::too_many_arguments)]
fn bindings(ui: &mut Ui, gshift: &mut bool, edit: &mut ProfileV1, kind: DeviceKind, dev_name: &str, sel: u16, accent: egui::Color32, name_w: f32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("ASIGNACIONES").font(theme::mono(11.0)).color(MUTED));
        ui.add_space(8.0);
        widgets::segmented(ui, gshift, &[(false, "NORMAL"), (true, "CAPA G-SHIFT")], accent);
    });
    let names = button_names(kind, dev_name, edit.buttons.len());
    let layer = if *gshift { &mut edit.gshift } else { &mut edit.buttons };
    for (i, b) in layer.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(name_w, 24.0), Sense::hover());
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, &names[i], theme::body(13.0), TEXT);
            binding_editor(ui, &format!("b{sel}-{}-{i}", *gshift), b, kind == DeviceKind::Keyboard);
            ui.label(RichText::new(b.label()).font(theme::mono(11.0)).color(alpha(CYAN, 0.7)));
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Disabled,
    Mouse,
    Key,
    Media,
    Special,
    Profile,
    Raw,
}

fn kind_of(b: &Binding) -> Kind {
    match b {
        Binding::Disabled => Kind::Disabled,
        Binding::Mouse(_) => Kind::Mouse,
        Binding::Key { .. } => Kind::Key,
        Binding::Consumer(_) => Kind::Media,
        Binding::Special(_) => Kind::Special,
        Binding::Profile(_) => Kind::Profile,
        Binding::Raw(_) => Kind::Raw,
    }
}

/// Returns true on change.
fn binding_editor(ui: &mut Ui, id: &str, b: &mut Binding, keyboard: bool) -> bool {
    let before = *b;
    ui.push_id(id, |ui| {
        let mut k = kind_of(b);
        let kinds: Vec<(Kind, &str)> = {
            let mut v = vec![(Kind::Disabled, "Desactivado"), (Kind::Mouse, "Ratón"), (Kind::Key, "Tecla"), (Kind::Media, "Multimedia")];
            if !keyboard {
                v.push((Kind::Special, "Función"));
            }
            if keyboard {
                v.push((Kind::Profile, "Perfil M"));
            }
            if k == Kind::Raw {
                v.push((Kind::Raw, "Personalizado"));
            }
            v
        };
        let label = kinds.iter().find(|(x, _)| *x == k).map(|(_, l)| *l).unwrap_or("?");
        egui::ComboBox::from_id_salt("kind").width(110.0).selected_text(label).show_ui(ui, |ui| {
            for (kk, l) in &kinds {
                ui.selectable_value(&mut k, *kk, *l);
            }
        });
        if k != kind_of(b) {
            *b = match k {
                Kind::Disabled => Binding::Disabled,
                Kind::Mouse => Binding::Mouse(1),
                Kind::Key => Binding::Key { modifiers: 0, key: 0x3a },
                Kind::Media => Binding::Consumer(0x00cd),
                Kind::Special => Binding::Special(Special::CycleDpi),
                Kind::Profile => Binding::Profile(1),
                Kind::Raw => *b,
            };
        }
        match b {
            Binding::Mouse(mask) => {
                let opts = [(1u16, "Clic izquierdo"), (2, "Clic derecho"), (4, "Clic central"), (8, "Atrás"), (16, "Adelante")];
                let cur = opts.iter().find(|(m, _)| m == mask).map(|(_, l)| *l).unwrap_or("Varios");
                egui::ComboBox::from_id_salt("mouse").width(150.0).selected_text(cur).show_ui(ui, |ui| {
                    for (m, l) in opts {
                        ui.selectable_value(mask, m, l);
                    }
                });
            }
            Binding::Key { modifiers, key } => {
                let cur = mk_core::keys::key_label(*key);
                egui::ComboBox::from_id_salt("key").width(90.0).height(320.0).selected_text(cur).show_ui(ui, |ui| {
                    for (u, l) in KEYS {
                        ui.selectable_value(key, *u, *l);
                    }
                });
                for (bit, l) in MODIFIERS {
                    let on = *modifiers & bit != 0;
                    if widgets::chip(ui, l, on, CYAN) {
                        *modifiers ^= bit;
                    }
                }
            }
            Binding::Consumer(u) => {
                let cur = mk_core::keys::consumer_label(*u);
                egui::ComboBox::from_id_salt("media").width(170.0).selected_text(cur).show_ui(ui, |ui| {
                    for (c, l) in CONSUMER {
                        ui.selectable_value(u, *c, *l);
                    }
                });
            }
            Binding::Special(sp) => {
                egui::ComboBox::from_id_salt("special").width(170.0).selected_text(sp.label()).show_ui(ui, |ui| {
                    for s in Special::ALL {
                        ui.selectable_value(sp, s, s.label());
                    }
                });
            }
            Binding::Profile(n) => {
                egui::ComboBox::from_id_salt("prof").width(80.0).selected_text(format!("M{n}")).show_ui(ui, |ui| {
                    for i in 1..=3u8 {
                        ui.selectable_value(n, i, format!("M{i}"));
                    }
                });
            }
            Binding::Raw(_) => {
                ui.label(RichText::new(b.label()).font(theme::mono(11.0)).color(MUTED));
            }
            Binding::Disabled => {}
        }
    });
    *b != before
}

