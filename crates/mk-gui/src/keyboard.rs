// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Per-key lighting editor: draws the physical layout and lets the user paint.

use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui};
use mk_core::config::PerKey;
use mk_core::layout::Key;
use mk_core::lighting::Rgb;

use crate::theme::{self, alpha, CYAN, MUTED};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Picker,
}

pub fn color_of(per_key: &PerKey, zone: u8) -> Rgb {
    per_key.keys.get(&zone).copied().unwrap_or(per_key.base)
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// Returns true when the frame changed.
pub fn editor(ui: &mut Ui, keys: &[Key], per_key: &mut PerKey, brush: &mut [u8; 3], tool: Tool, available: &[u8]) -> bool {
    let max_x = keys.iter().map(|k| k.x + k.w).fold(0.0, f32::max);
    let max_y = keys.iter().map(|k| k.y + k.h).fold(0.0, f32::max);
    let width = ui.available_width();
    let unit = (width / max_x).min(46.0);
    let size = vec2(max_x * unit, max_y * unit);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let p = ui.painter();

    // Chassis
    let chassis = rect.expand(8.0);
    p.rect_filled(chassis, 10.0, Color32::from_rgb(8, 11, 18));
    p.rect_stroke(chassis, 10.0, Stroke::new(1.0, alpha(CYAN, 0.15)), egui::StrokeKind::Inside);

    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    let painting = resp.is_pointer_button_down_on() || resp.clicked();
    let mut changed = false;
    let mut hovered_label = None;

    for k in keys {
        let r = Rect::from_min_size(pos2(rect.left() + k.x * unit, rect.top() + k.y * unit), vec2(k.w * unit, k.h * unit)).shrink(2.5);
        let present = available.contains(&k.zone);
        let color = color_of(per_key, k.zone);
        let lit = c32(color);
        let lum = (0.2126 * color.r as f32 + 0.7152 * color.g as f32 + 0.0722 * color.b as f32) / 255.0;
        let hover = pointer.is_some_and(|pt| r.contains(pt));

        // Under-glow
        if present && lum > 0.02 {
            p.rect_filled(r.expand(2.5), 6.0, alpha(lit, 0.18));
        }
        p.rect_filled(r, 4.0, theme::lerp(Color32::from_rgb(12, 16, 26), lit, 0.22));
        let edge = if hover { theme::TEXT } else if present { alpha(lit, 0.9) } else { alpha(MUTED, 0.3) };
        p.rect_stroke(r, 4.0, Stroke::new(if hover { 1.8 } else { 1.0 }, edge), egui::StrokeKind::Inside);
        // Keycap legend lit by the key's own colour
        let legend = if lum < 0.08 { alpha(theme::TEXT, 0.35) } else { theme::lerp(lit, Color32::WHITE, 0.55) };
        let fs = if k.label.chars().count() > 3 { unit * 0.24 } else { unit * 0.32 };
        p.text(r.center(), Align2::CENTER_CENTER, k.label, theme::body(fs.max(9.0)), legend);

        if hover {
            hovered_label = Some((k.label, k.zone, color));
            if painting && present {
                match tool {
                    Tool::Brush => {
                        let new = Rgb::new(brush[0], brush[1], brush[2]);
                        if color != new {
                            if new == per_key.base {
                                per_key.keys.remove(&k.zone);
                            } else {
                                per_key.keys.insert(k.zone, new);
                            }
                            changed = true;
                        }
                    }
                    Tool::Picker => {
                        *brush = [color.r, color.g, color.b];
                    }
                }
            }
        }
    }

    if let Some((label, zone, color)) = hovered_label {
        let txt = format!("{}  ·  zona {}  ·  {}", if label.is_empty() { "Espacio" } else { label }, zone, color.hex().to_uppercase());
        p.text(pos2(chassis.right(), chassis.bottom() + 12.0), Align2::RIGHT_CENTER, txt, theme::mono(11.0), MUTED);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    ui.add_space(14.0);
    changed
}

pub fn preset(name: &str, keys: &[Key]) -> PerKey {
    let mut pk = PerKey { base: Rgb::new(0, 229, 255), keys: Default::default() };
    match name {
        "synthwave" => {
            let max_x = keys.iter().map(|k| k.x + k.w).fold(1.0, f32::max);
            pk.base = Rgb::new(255, 43, 214);
            for k in keys {
                let t = (k.x + k.w / 2.0) / max_x;
                let c = theme::lerp(theme::MAGENTA, Color32::from_rgb(0, 229, 255), t);
                pk.keys.insert(k.zone, Rgb::new(c.r(), c.g(), c.b()));
            }
        }
        "wasd" => {
            pk.base = Rgb::new(0, 40, 90);
            for k in keys {
                if matches!(k.label, "W" | "A" | "S" | "D" | "↑" | "↓" | "←" | "→") {
                    pk.keys.insert(k.zone, Rgb::new(255, 43, 214));
                } else if k.label.starts_with('G') && k.label.len() == 2 {
                    pk.keys.insert(k.zone, Rgb::new(255, 176, 32));
                } else if k.label == "LOGO" {
                    pk.keys.insert(k.zone, Rgb::new(0, 229, 255));
                }
            }
        }
        "off" => pk.base = Rgb::new(0, 0, 0),
        _ => {}
    }
    pk
}
