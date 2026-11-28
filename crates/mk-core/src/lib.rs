// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! MKUltra core: HID++ transport, device features, configuration model and
//! the apply engine shared by the service and the GUI.

pub mod apply;
pub mod config;
pub mod discovery;
pub mod error;
pub mod hotplug;
pub mod hidpp;
pub mod layout;
pub mod keys;
pub mod lighting;
pub mod macros;
pub mod onboard;
pub mod openmouse;
pub mod transport;

pub use hidapi::HidApi;
