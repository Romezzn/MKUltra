#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.


mod agent;
mod app;
mod input;
mod macro_ui;
mod keyboard;
mod onboard_ui;
mod service;
mod theme;
mod widgets;
mod worker;

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--agent") {
        agent::run();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MK//ULTRA")
            .with_inner_size([1480.0, std::env::var("MKULTRA_HEIGHT").ok().and_then(|h| h.parse().ok()).unwrap_or(940.0)])
            .with_min_inner_size([1180.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native("MKUltra", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
