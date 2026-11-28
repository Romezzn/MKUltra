// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! MKUltra service: enforces the saved device configuration from boot,
//! before anyone signs in, and again whenever a device reconnects or wakes.
//!
//! Usage:
//!   mkultra-service install     register + start the service (admin)
//!   mkultra-service uninstall   stop + remove the service (admin)
//!   mkultra-service update      stop the service and re-register it with this binary (admin)
//!   mkultra-service start|stop
//!   mkultra-service run         run the enforcement loop in this console
//!   (no arguments)              entry point used by the Service Control Manager

mod enforcer;
mod logger;
mod svc;

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let result = match arg.as_str() {
        "install" => svc::install(),
        "uninstall" => svc::uninstall(),
        "update" => svc::update(),
        "start" => svc::start(),
        "stop" => svc::stop(),
        "run" => {
            logger::init(true);
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            enforcer::run(stop);
            Ok(())
        }
        "" => svc::dispatch(),
        other => Err(anyhow::anyhow!("orden desconocida: {other}")),
    };
    if let Err(e) = result {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

