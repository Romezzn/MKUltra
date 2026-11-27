// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Custom-painted HUD widgets.

use egui::{pos2, vec2, Align2, Color32, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};

use crate::theme::{self, alpha, CYAN, DIM, MAGENTA, MUTED, PANEL, TEXT};

/// Rectangle with the top-left and bottom-right corners cut off.
pub fn chamfer(rect: Rect, cut: f32) -> Vec<Pos2> {
    vec![
        pos2(rect.left() + cut, rect.top()),
        rect.right_top(),
        pos2(rect.right(), rect.bottom() - cut),
        pos2(rect.right() - cut, rect.bottom()),
        rect.left_bottom(),
        pos2(rect.left(), rect.top() + cut),
    ]
}

/// Outline with a soft neon bloom.
pub fn glow_outline(painter: &egui::Painter, points: &[Pos2], color: Color32, strength: f32) {
    for (w, a) in [(7.0, 0.05), (4.0, 0.10), (2.0, 0.25)] {
        painter.add(Shape::closed_line(points.to_vec(), Stroke::new(w, alpha(color, a * strength))));
    }
    painter.add(Shape::closed_line(points.to_vec(), Stroke::new(1.0, alpha(color, 0.9 * strength.min(1.0)))));
}

/// Text with a bloom behind it.
pub fn glow_text(painter: &egui::Painter, pos: Pos2, anchor: Align2, text: &str, font: egui::FontId, color: Color32) -> Rect {
    for (off, a) in [(2.0, 0.10), (1.0, 0.18)] {
        for d in [vec2(-off, 0.0), vec2(off, 0.0), vec2(0.0, -off), vec2(0.0, off)] {
            painter.text(pos + d, anchor, text, font.clone(), alpha(color, a));
        }
    }
    painter.text(pos, anchor, text, font, color)
}

/// A HUD panel: chamfered translucent card with a numbered title strip.
pub fn panel<R>(ui: &mut Ui, tag: &str, title: &str, accent: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let bg = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 40, bottom: 16 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    let rect = inner.response.rect;
    let painter = ui.painter();
    let pts = chamfer(rect, 14.0);
    painter.set(bg, Shape::convex_polygon(pts.clone(), PANEL, Stroke::NONE));
    painter.add(Shape::closed_line(pts, Stroke::new(1.0, alpha(accent, 0.22))));
    // Title strip
    let y = rect.top() + 20.0;
    painter.text(pos2(rect.left() + 18.0, y), Align2::LEFT_CENTER, tag, theme::mono(11.0), alpha(accent, 0.9));
    let tag_w = 11.0 * 0.62 * tag.chars().count() as f32;
    painter.text(pos2(rect.left() + 28.0 + tag_w, y), Align2::LEFT_CENTER, title, theme::display(14.0), TEXT);
    // Accent bar + corner ticks
    painter.line_segment([pos2(rect.left() + 14.0, rect.top()), pos2(rect.left() + 90.0, rect.top())], Stroke::new(2.0, accent));
    painter.line_segment([pos2(rect.right() - 40.0, rect.bottom()), pos2(rect.right() - 14.0, rect.bottom())], Stroke::new(2.0, alpha(accent, 0.6)));
    for i in 0..3 {
        let x = rect.right() - 16.0 - i as f32 * 7.0;
        painter.rect_filled(Rect::from_center_size(pos2(x, y), vec2(3.0, 3.0)), 0.0, alpha(accent, 0.25 + 0.25 * i as f32));
    }
    inner.inner
}

/// Chamfered neon button.
pub fn button(ui: &mut Ui, text: &str, color: Color32, enabled: bool) -> Response {
    let font = theme::display(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), TEXT);
    let size = vec2(galley.size().x + 34.0, 34.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let c = if enabled { color } else { DIM };
    let fill = if pressed { alpha(c, 0.45) } else if hovered { alpha(c, 0.25) } else { alpha(c, 0.10) };
    let pts = chamfer(rect, 8.0);
    p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    if hovered {
        glow_outline(p, &pts, c, 1.0);
    } else {
        p.add(Shape::closed_line(pts, Stroke::new(1.0, alpha(c, 0.7))));
    }
    p.text(rect.center(), Align2::CENTER_CENTER, text, font, if enabled { TEXT } else { MUTED });
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Small rounded chip; returns true when clicked.
pub fn chip(ui: &mut Ui, text: &str, active: bool, color: Color32) -> bool {
    let font = theme::mono(12.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, 24.0), Sense::click());
    let p = ui.painter();
    let fill = if active { alpha(color, 0.3) } else if resp.hovered() { alpha(color, 0.15) } else { alpha(color, 0.05) };
    p.rect_filled(rect, 3.0, fill);
    p.rect_stroke(rect, 3.0, Stroke::new(1.0, alpha(color, if active { 0.9 } else { 0.35 })), egui::StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font, if active { TEXT } else { theme::lerp(MUTED, TEXT, 0.4) });
    resp.clicked()
}

/// Segmented selector. Returns true when the value changed.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, items: &[(T, &str)], color: Color32) -> bool {
    let font = theme::display(13.0);
    let h = 32.0;
    let widths: Vec<f32> = items
        .iter()
        .map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x + 28.0)
        .collect();
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let p = ui.painter().clone();
    p.add(Shape::convex_polygon(chamfer(rect, 8.0), alpha(theme::BG, 0.6), Stroke::new(1.0, alpha(color, 0.3))));
    let mut x = rect.left();
    let mut changed = false;
    for ((item, label), w) in items.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, h));
        let resp = ui.interact(r, ui.scope_id().with(("seg", label, x as i32)), Sense::click());
        let active = *value == *item;
        if active {
            let inner = r.shrink(3.0);
            p.add(Shape::convex_polygon(chamfer(inner, 6.0), alpha(color, 0.28), Stroke::new(1.0, color)));
        } else if resp.hovered() {
            p.rect_filled(r.shrink(3.0), 2.0, alpha(color, 0.08));
        }
        p.text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), if active { TEXT } else { MUTED });
        if resp.clicked() && !active {
            *value = item.clone();
            changed = true;
        }
        x += w;
    }
    changed
}

/// Horizontal neon slider over a sorted list of allowed values.
pub fn slider_options(ui: &mut Ui, value: &mut u16, options: &[u16], width: f32) -> bool {
    if options.is_empty() {
        return false;
    }
    let mut idx = options.iter().position(|v| *v >= *value).unwrap_or(options.len() - 1) as f32;
    let changed = slider_raw(ui, &mut idx, 0.0, (options.len() - 1) as f32, width);
    let new = options[idx.round() as usize];
    if new != *value && changed {
        *value = new;
        return true;
    }
    false
}

/// Horizontal neon slider for a continuous value; returns true on change.
pub fn slider(ui: &mut Ui, value: &mut f32, min: f32, max: f32, width: f32) -> bool {
    slider_raw(ui, value, min, max, width)
}

fn slider_raw(ui: &mut Ui, value: &mut f32, min: f32, max: f32, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    let p = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 4.0));
    let t = if max > min { ((*value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
    p.rect_filled(track, 2.0, alpha(DIM, 0.6));
    // Gradient fill cyan -> magenta
    let filled = Rect::from_min_max(track.min, pos2(track.left() + track.width() * t, track.bottom()));
    let mut mesh = Mesh::default();
    let end = theme::lerp(CYAN, MAGENTA, t);
    mesh.colored_vertex(filled.left_top(), CYAN);
    mesh.colored_vertex(filled.right_top(), end);
    mesh.colored_vertex(filled.right_bottom(), end);
    mesh.colored_vertex(filled.left_bottom(), CYAN);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
    // Ticks
    for i in 0..=10 {
        let x = track.left() + track.width() * i as f32 / 10.0;
        p.line_segment([pos2(x, track.bottom() + 5.0), pos2(x, track.bottom() + if i % 5 == 0 { 10.0 } else { 7.0 })], Stroke::new(1.0, alpha(MUTED, 0.5)));
    }
    // Knob: diamond with bloom
    let kx = track.left() + track.width() * t;
    let c = pos2(kx, track.center().y);
    let s = if resp.hovered() || resp.dragged() { 9.0 } else { 7.5 };
    let diamond = vec![pos2(c.x, c.y - s), pos2(c.x + s, c.y), pos2(c.x, c.y + s), pos2(c.x - s, c.y)];
    p.circle_filled(c, s * 1.8, alpha(end, 0.12));
    p.add(Shape::convex_polygon(diamond, theme::BG, Stroke::new(2.0, end)));
    p.circle_filled(c, 2.0, end);

    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on() {
            let nt = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let nv = min + nt * (max - min);
            if (nv - *value).abs() > f32::EPSILON {
                *value = nv;
                return true;
            }
        }
    }
    false
}

/// Toggle switch with a label. Returns true when flipped.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str, color: Color32) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 22.0), Sense::click());
        if resp.clicked() {
            *on = !*on;
            changed = true;
        }
        let t = ui.ctx().animate_bool(resp.id, *on);
        let p = ui.painter();
        let c = theme::lerp(DIM, color, t);
        p.rect_filled(rect, 11.0, alpha(c, 0.25));
        p.rect_stroke(rect, 11.0, Stroke::new(1.0, c), egui::StrokeKind::Inside);
        let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
        p.circle_filled(pos2(x, rect.center().y), 9.0, alpha(c, 0.2));
        p.circle_filled(pos2(x, rect.center().y), 6.0, theme::lerp(MUTED, color, t));
        ui.label(egui::RichText::new(label).font(theme::body(14.0)));
    });
    changed
}

/// Battery gauge: segmented cells.
pub fn battery(ui: &mut Ui, percent: u8, charging: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(84.0, 18.0), Sense::hover());
    let p = ui.painter();
    let color = if charging {
        theme::GREEN
    } else if percent <= 20 {
        theme::RED
    } else if percent <= 50 {
        theme::AMBER
    } else {
        theme::GREEN
    };
    let body = Rect::from_min_size(rect.min, vec2(76.0, 18.0));
    p.rect_stroke(body, 2.0, Stroke::new(1.0, alpha(color, 0.8)), egui::StrokeKind::Inside);
    p.rect_filled(Rect::from_min_size(pos2(body.right() + 1.0, body.top() + 5.0), vec2(3.0, 8.0)), 1.0, alpha(color, 0.8));
    let cells = 10;
    let lit = ((percent as f32 / 10.0).ceil() as usize).min(cells);
    for i in 0..cells {
        let cw = (body.width() - 6.0) / cells as f32;
        let r = Rect::from_min_size(pos2(body.left() + 3.0 + i as f32 * cw, body.top() + 3.0), vec2(cw - 1.5, 12.0));
        p.rect_filled(r, 0.0, if i < lit { color } else { alpha(DIM, 0.4) });
    }
}

/// Palette of quick colours plus the full picker.
pub fn color_row(ui: &mut Ui, rgb: &mut [u8; 3]) -> bool {
    const SWATCHES: [[u8; 3]; 10] = [
        [0, 229, 255],
        [255, 43, 214],
        [140, 60, 255],
        [61, 255, 162],
        [255, 176, 32],
        [255, 59, 92],
        [255, 255, 255],
        [0, 90, 255],
        [255, 110, 0],
        [0, 0, 0],
    ];
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for s in SWATCHES {
            let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let c = Color32::from_rgb(s[0], s[1], s[2]);
            let p = ui.painter();
            let sel = *rgb == s;
            p.rect_filled(rect.shrink(2.0), 2.0, c);
            p.rect_stroke(rect, 3.0, Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { TEXT } else { alpha(TEXT, 0.15) }), egui::StrokeKind::Inside);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && !sel {
                *rgb = s;
                changed = true;
            }
        }
        ui.add_space(6.0);
        if ui.color_edit_button_srgb(rgb).changed() {
            changed = true;
        }
        ui.label(egui::RichText::new(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])).font(theme::mono(12.0)).color(MUTED));
    });
    changed
}

/// Vector glyphs for the device list.
pub fn device_icon(painter: &egui::Painter, rect: Rect, keyboard: bool, color: Color32) {
    let s = Stroke::new(1.5, color);
    if keyboard {
        let body = Rect::from_center_size(rect.center(), vec2(rect.width() * 0.9, rect.height() * 0.5));
        painter.rect_stroke(body, 3.0, s, egui::StrokeKind::Inside);
        for row in 0..3 {
            for col in 0..7 {
                let x = body.left() + 5.0 + col as f32 * (body.width() - 10.0) / 6.0;
                let y = body.top() + 5.0 + row as f32 * (body.height() - 10.0) / 2.0;
                painter.circle_filled(pos2(x, y), 1.2, color);
            }
        }
    } else {
        let body = Rect::from_center_size(rect.center(), vec2(rect.width() * 0.5, rect.height() * 0.85));
        painter.rect_stroke(body, body.width() * 0.48, s, egui::StrokeKind::Inside);
        painter.line_segment([pos2(body.center().x, body.top() + 3.0), pos2(body.center().x, body.top() + body.height() * 0.35)], s);
        painter.line_segment([pos2(body.left() + 2.0, body.top() + body.height() * 0.38), pos2(body.right() - 2.0, body.top() + body.height() * 0.38)], Stroke::new(1.0, alpha(color, 0.6)));
    }
}

/// Animated backdrop: gradient, perspective grid and a slow scan beam.
pub fn backdrop(ui: &Ui, rect: Rect) {
    let p = ui.painter();
    let time = ui.ctx().input(|i| i.time) as f32;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), theme::BG_HI);
    mesh.colored_vertex(rect.right_top(), theme::BG);
    mesh.colored_vertex(rect.right_bottom(), Color32::from_rgb(8, 4, 20));
    mesh.colored_vertex(rect.left_bottom(), theme::BG);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));

    let step = 42.0;
    let grid = alpha(CYAN, 0.035);
    let mut x = rect.left() - (time * 4.0) % step;
    while x < rect.right() {
        p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, grid));
        x += step;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, grid));
        y += step;
    }
    // Horizon glow at the bottom
    for i in 0..18 {
        let h = i as f32 * 8.0;
        let r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - h - 8.0), pos2(rect.right(), rect.bottom() - h));
        p.rect_filled(r, 0.0, alpha(MAGENTA, 0.012 * (18 - i) as f32 / 18.0));
    }
    // Scan beam
    let period = 9.0;
    let by = rect.top() + ((time % period) / period) * rect.height();
    for i in 0..12 {
        let a = 0.018 * (12 - i) as f32 / 12.0;
        p.line_segment([pos2(rect.left(), by - i as f32 * 3.0), pos2(rect.right(), by - i as f32 * 3.0)], Stroke::new(3.0, alpha(CYAN, a)));
    }
}
