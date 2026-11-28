#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.


mod agent;
mod app;
mod chrome;
mod input;
mod install;
mod macro_ui;
mod keyboard;
mod onboard_ui;
mod service;
mod settings;
mod theme;
mod widgets;
mod window;
mod worker;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--agent") => {
            agent::run();
            return Ok(());
        }
        Some("--install-elevated") => std::process::exit(install::install_elevated(&args[1..])),
        Some("--install") => std::process::exit(install::install_cli(&args[1..])),
        Some("--uninstall") => std::process::exit(install::uninstall()),
        Some("--uninstall-elevated") => std::process::exit(install::uninstall_elevated()),
        _ => {}
    }
    // Developer captures run beside the user's instance.
    let capture = std::env::var("MKULTRA_SHOT").is_ok();
    let instance = if capture {
        None
    } else {
        match window::claim_instance() {
            Some(i) => Some(i),
            None => return Ok(()), // already running: it has been brought to front
        }
    };
    let start_hidden = args.iter().any(|a| a == "--minimized") && !capture;
    if start_hidden {
        window::VISIBLE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MK//ULTRA")
            .with_icon(window::icon_data(64))
            .with_decorations(false)
            .with_visible(!start_hidden)
            .with_inner_size([1480.0, std::env::var("MKULTRA_HEIGHT").ok().and_then(|h| h.parse().ok()).unwrap_or(976.0)])
            .with_min_inner_size([1180.0, 796.0]),
        // Not remembered: a window closed while hidden in the tray or
        // minimized would come back off-screen (-32000, -32000).
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native("MKUltra", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, instance, start_hidden)))));
    window::remove_tray();
    result
}
