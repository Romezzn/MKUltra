// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum HidppError {
    #[error("HID error: {0}")]
    Hid(#[from] hidapi::HidError),
    #[error("no usable HID++ interface")]
    NoInterface,
    #[error("parameters too long ({0} bytes)")]
    ParamsTooLong(usize),
    #[error("device did not answer feature 0x{feature:02x} fn {function}")]
    Timeout { feature: u8, function: u8 },
    #[error("device disconnected")]
    Disconnected,
    #[error("device error: {}", device_error_name(*.0))]
    Device(u8),
    #[error("receiver error 0x{0:02x}")]
    Receiver(u8),
    #[error("feature 0x{0:04x} not supported by this device")]
    Unsupported(u16),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, HidppError>;

pub fn device_error_name(code: u8) -> String {
    match code {
        0x01 => "unknown request".into(),
        0x02 => "invalid argument".into(),
        0x03 => "value out of range".into(),
        0x04 => "hardware error".into(),
        0x05 => "internal error".into(),
        0x06 => "invalid feature index".into(),
        0x07 => "invalid function".into(),
        0x08 => "device busy".into(),
        0x09 => "unsupported".into(),
        c => format!("0x{c:02x}"),
    }
}
