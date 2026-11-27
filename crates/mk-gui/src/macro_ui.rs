// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! G-key macro editor + agent controls.

use egui::{RichText, Ui};
use mk_core::config::DeviceConfig;
use mk_core::keys::{CONSUMER, KEYS, MODIFIERS};
use mk_core::macros::{macro_key, Macro, Step};

use crate::agent;
use crate::theme::{self, alpha, AMBER, CYAN, GREEN, MAGENTA, MUTED, RED, TEXT};
use crate::widgets;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Draft {
    Tap,
    Down,
    Up,
    Text,
    Delay,
    Media,
    Launch,
}

pub struct MacroUi {
    bank: u16,
    gkey: u8,
    draft: Draft,
    mods: u8,
    key: u8,
    text: String,
    delay: u32,
    media: u16,
    launch: String,
    agent_running: bool,
    autostart: bool,
    checked: std::time::Instant,
}

impl Default for MacroUi {
    fn default() -> Self {
        Self {
            bank: 1,
            gkey: 1,
            draft: Draft::Tap,
            mods: 0,
            key: 0x04,
            text: String::new(),
            delay: 100,
            media: 0x00cd,
            launch: String::new(),
            agent_running: agent::is_running(),
            autostart: agent::autostart_enabled(),
            checked: std::time::Instant::now(),
        }
    }
}

/// Draws the panel. Returns a log line when something happened.
pub fn panel(ui: &mut Ui, st: &mut MacroUi, edit: &mut DeviceConfig, gkeys: u8, saved: bool) -> Option<(bool, String)> {
    let mut log = None;
    if st.checked.elapsed().as_secs() >= 2 {
        st.checked = std::time::Instant::now();
        st.agent_running = agent::is_running();
    }
    widgets::panel(ui, "08 //", "MACROS DE TECLAS G", MAGENTA, |ui| {
        // Agent strip
        ui.horizontal(|ui| {
            let c = if st.agent_running { GREEN } else { AMBER };
            ui.label(RichText::new(if st.agent_running { "● AGENTE ACTIVO" } else { "● AGENTE PARADO" }).font(theme::mono(12.0)).color(c));
            if !st.agent_running && widgets::chip(ui, "▶ INICIAR AGENTE", false, GREEN) {
                log = Some(match agent::spawn_detached() {
                    Ok(()) => (true, "Agente de macros iniciado".to_string()),
                    Err(e) => (false, format!("No se pudo iniciar el agente: {e}")),
                });
            }
            if st.agent_running && widgets::chip(ui, "■ DETENER AGENTE", false, RED) {
                log = Some(if agent::request_stop() {
                    (true, "Agente detenido: teclas G de vuelta a memoria interna".to_string())
                } else {
                    (false, "No se pudo contactar con el agente".to_string())
                });
            }
            ui.add_space(12.0);
            let mut auto = st.autostart;
            if widgets::toggle(ui, &mut auto, "Iniciar el agente con Windows", GREEN) {
                if agent::set_autostart(auto) {
                    st.autostart = auto;
                }
            }
        });
        ui.label(
            RichText::new("Las macros necesitan tu sesión de Windows: las ejecuta el agente. Mientras está activo, las teclas G sin macro hacen lo que tengan en memoria interna y M1–M3 cambian de banco de macros.")
                .font(theme::body(12.0))
                .color(MUTED),
        );
        if !saved {
            ui.label(RichText::new("Pulsa «GUARDAR Y FORZAR» para que el agente vea los cambios.").font(theme::body(12.0)).color(AMBER));
        }
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            widgets::segmented(ui, &mut st.bank, &[(1, "M1"), (2, "M2"), (3, "M3")], AMBER);
            ui.add_space(10.0);
            let labels: Vec<(u8, String)> = (1..=gkeys.max(1))
                .map(|g| {
                    let has = edit.macros.contains_key(&macro_key(st.bank, g));
                    (g, format!("G{g}{}", if has { " ●" } else { "" }))
                })
                .collect();
            let items: Vec<(u8, &str)> = labels.iter().map(|(g, l)| (*g, l.as_str())).collect();
            widgets::segmented(ui, &mut st.gkey, &items, MAGENTA);
        });

        let key = macro_key(st.bank, st.gkey);
        ui.add_space(4.0);
        match edit.macros.get_mut(&key) {
            None => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{key}: sin macro, usa su asignación interna.")).color(MUTED));
                    if widgets::chip(ui, "+ CREAR MACRO", false, MAGENTA) {
                        edit.macros.insert(key.clone(), Macro { name: format!("Macro {key}"), steps: Vec::new() });
                    }
                });
                ui.label(
                    RichText::new("También puedes grabarla en el teclado: MR → tecla G → escribe → MR (con el agente activo).")
                        .font(theme::body(12.0))
                        .color(alpha(MUTED, 0.9)),
                );
            }
            Some(m) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("NOMBRE").font(theme::mono(11.0)).color(MUTED));
                    ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(260.0));
                });
                let mut remove: Option<usize> = None;
                let mut swap: Option<(usize, usize)> = None;
                let n = m.steps.len();
                for (i, s) in m.steps.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{:>2}", i + 1)).font(theme::mono(12.0)).color(MUTED));
                        let col = match s {
                            Step::Delay { .. } => MUTED,
                            Step::Text { .. } => GREEN,
                            Step::Launch { .. } => AMBER,
                            _ => TEXT,
                        };
                        ui.label(RichText::new(s.label()).font(theme::body(14.0)).color(col));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::chip(ui, "✕", false, RED) {
                                remove = Some(i);
                            }
                            if i + 1 < n && widgets::chip(ui, "↓", false, CYAN) {
                                swap = Some((i, i + 1));
                            }
                            if i > 0 && widgets::chip(ui, "↑", false, CYAN) {
                                swap = Some((i, i - 1));
                            }
                        });
                    });
                }
                if m.steps.is_empty() {
                    ui.label(RichText::new("Macro vacía: añade pasos abajo.").color(MUTED));
                }
                if let Some(i) = remove {
                    m.steps.remove(i);
                }
                if let Some((a, b)) = swap {
                    m.steps.swap(a, b);
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    widgets::segmented(
                        ui,
                        &mut st.draft,
                        &[
                            (Draft::Tap, "TECLA"),
                            (Draft::Down, "MANTENER"),
                            (Draft::Up, "SOLTAR"),
                            (Draft::Text, "TEXTO"),
                            (Draft::Delay, "ESPERA"),
                            (Draft::Media, "MEDIA"),
                            (Draft::Launch, "ABRIR"),
                        ],
                        CYAN,
                    );
                });
                ui.horizontal(|ui| {
                    match st.draft {
                        Draft::Tap | Draft::Down | Draft::Up => {
                            egui::ComboBox::from_id_salt("mk-key").width(110.0).height(320.0).selected_text(mk_core::keys::key_label(st.key)).show_ui(ui, |ui| {
                                ui.selectable_value(&mut st.key, 0, "(solo modificadores)");
                                for (u, l) in KEYS {
                                    ui.selectable_value(&mut st.key, *u, *l);
                                }
                            });
                            for (bit, l) in MODIFIERS {
                                if widgets::chip(ui, l, st.mods & bit != 0, CYAN) {
                                    st.mods ^= bit;
                                }
                            }
                        }
                        Draft::Text => {
                            ui.add(egui::TextEdit::singleline(&mut st.text).hint_text("texto a escribir").desired_width(320.0));
                        }
                        Draft::Delay => {
                            ui.add(egui::DragValue::new(&mut st.delay).range(1..=60_000).suffix(" ms").speed(5.0));
                        }
                        Draft::Media => {
                            egui::ComboBox::from_id_salt("mk-media").width(180.0).selected_text(mk_core::keys::consumer_label(st.media)).show_ui(ui, |ui| {
                                for (c, l) in CONSUMER {
                                    ui.selectable_value(&mut st.media, *c, *l);
                                }
                            });
                        }
                        Draft::Launch => {
                            ui.add(egui::TextEdit::singleline(&mut st.launch).hint_text("programa, archivo o URL").desired_width(320.0));
                        }
                    }
                    if widgets::chip(ui, "+ AÑADIR", false, GREEN) {
                        let step = match st.draft {
                            Draft::Tap => Some(Step::Tap { modifiers: st.mods, key: st.key }),
                            Draft::Down => Some(Step::Down { modifiers: st.mods, key: st.key }),
                            Draft::Up => Some(Step::Up { modifiers: st.mods, key: st.key }),
                            Draft::Text => (!st.text.is_empty()).then(|| Step::Text { text: st.text.clone() }),
                            Draft::Delay => Some(Step::Delay { ms: st.delay }),
                            Draft::Media => Some(Step::Media { usage: st.media }),
                            Draft::Launch => (!st.launch.is_empty()).then(|| Step::Launch { target: st.launch.clone() }),
                        };
                        if let Some(s) = step {
                            m.steps.push(s);
                        }
                    }
                });
                ui.add_space(6.0);
                let mut delete = false;
                ui.horizontal(|ui| {
                    if widgets::button(ui, "▶ PROBAR EN 3 s", GREEN, !m.steps.is_empty()).clicked() {
                        let steps = m.steps.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_secs(3));
                            crate::input::run_steps(&steps);
                        });
                        log = Some((true, "La macro se ejecutará en 3 s: pon el foco donde quieras probarla".to_string()));
                    }
                    if widgets::button(ui, "BORRAR MACRO", RED, true).clicked() {
                        delete = true;
                    }
                });
                if delete {
                    edit.macros.remove(&key);
                }
            }
        }
    });
    log
}
