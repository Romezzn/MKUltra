// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Visual identity: deep-space background, cyan/magenta neon accents, HUD
//! geometry. Fonts come from Windows itself (Bahnschrift, Cascadia, Segoe UI
//! Symbol) so nothing needs to be bundled.

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};

pub const BG: Color32 = Color32::from_rgb(4, 6, 13);
pub const BG_HI: Color32 = Color32::from_rgb(10, 16, 32);
pub const PANEL: Color32 = Color32::from_rgba_premultiplied(9, 15, 28, 214);
pub const PANEL_HI: Color32 = Color32::from_rgba_premultiplied(14, 24, 44, 230);
pub const CYAN: Color32 = Color32::from_rgb(0, 229, 255);
pub const MAGENTA: Color32 = Color32::from_rgb(255, 43, 214);
pub const AMBER: Color32 = Color32::from_rgb(255, 176, 32);
pub const GREEN: Color32 = Color32::from_rgb(61, 255, 162);
pub const RED: Color32 = Color32::from_rgb(255, 59, 92);
pub const TEXT: Color32 = Color32::from_rgb(215, 249, 255);
pub const MUTED: Color32 = Color32::from_rgb(107, 130, 153);
pub const DIM: Color32 = Color32::from_rgb(52, 68, 90);

pub fn alpha(c: Color32, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

fn load(path: &str) -> Option<Arc<FontData>> {
    std::fs::read(path).ok().map(|b| Arc::new(FontData::from_owned(b)))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let f = |name: &str| format!(r"{win}\Fonts\{name}");

    let mut prop = Vec::new();
    let mut mono_fam = Vec::new();
    let mut disp = Vec::new();
    if let Some(d) = load(&f("bahnschrift.ttf")) {
        fonts.font_data.insert("bahn".into(), d);
        prop.push("bahn".to_string());
        disp.push("bahn".to_string());
    }
    for (name, file) in [("cascadia", "CascadiaMono.ttf"), ("consolas", "consola.ttf")] {
        if let Some(d) = load(&f(file)) {
            fonts.font_data.insert(name.into(), d);
            mono_fam.push(name.to_string());
            break;
        }
    }
    for (name, file) in [("segsym", "seguisym.ttf"), ("segui", "segoeui.ttf")] {
        if let Some(d) = load(&f(file)) {
            fonts.font_data.insert(name.into(), d);
        }
    }
    let fallbacks = ["segsym", "segui"];
    let p = fonts.families.entry(FontFamily::Proportional).or_default();
    let defaults = std::mem::take(p);
    p.extend(prop);
    p.extend(defaults.clone());
    p.extend(fallbacks.iter().map(|s| s.to_string()));
    let m = fonts.families.entry(FontFamily::Monospace).or_default();
    let mdefaults = std::mem::take(m);
    m.extend(mono_fam);
    m.extend(mdefaults);
    m.extend(fallbacks.iter().map(|s| s.to_string()));
    disp.extend(defaults);
    disp.extend(fallbacks.iter().map(|s| s.to_string()));
    fonts.families.insert(FontFamily::Name("display".into()), disp);
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = BG_HI;
        v.extreme_bg_color = Color32::from_rgb(6, 10, 20);
        v.hyperlink_color = CYAN;
        v.selection.bg_fill = alpha(CYAN, 0.35);
        v.selection.stroke = Stroke::new(1.0, CYAN);
        v.window_stroke = Stroke::new(1.0, alpha(CYAN, 0.4));
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, alpha(CYAN, 0.15));
        v.widgets.inactive.bg_fill = PANEL_HI;
        v.widgets.inactive.weak_bg_fill = PANEL_HI;
        v.widgets.hovered.bg_fill = alpha(CYAN, 0.2);
        v.widgets.hovered.weak_bg_fill = alpha(CYAN, 0.2);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, CYAN);
        v.widgets.active.bg_fill = alpha(CYAN, 0.35);
        v.widgets.active.weak_bg_fill = alpha(CYAN, 0.35);
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.scroll.bar_width = 6.0;
    });
}
