// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Universal device support through the OpenMouse drivers
//! (https://github.com/OpenMouse-Project, AGPL-3.0-or-later), run unmodified
//! in an embedded JavaScript engine. See NOTICE.md.

pub mod engine;
pub mod hidinfo;
pub mod universal;

pub use engine::{DriverMatch, Engine, EngineError, OpenInfo};
pub use hidinfo::{scan_interfaces, HidInterface, InputKind};
pub use universal::{GenericDevice, Universal};
