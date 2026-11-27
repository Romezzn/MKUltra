// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Pushes a `DeviceConfig` to a connected device.

use crate::config::DeviceConfig;
use crate::hidpp::{DeviceKind, LogiDevice, OnboardMode};

#[derive(Debug, Default, Clone)]
pub struct ApplyReport {
    pub applied: Vec<String>,
    pub failed: Vec<String>,
}

impl ApplyReport {
    fn step<T, E: std::fmt::Display>(&mut self, what: &str, r: Result<T, E>) {
        match r {
            Ok(_) => self.applied.push(what.to_string()),
            Err(e) => self.failed.push(format!("{what}: {e}")),
        }
    }
    pub fn ok(&self) -> bool {
        self.failed.is_empty()
    }
}

pub fn apply(dev: &LogiDevice, cfg: &DeviceConfig) -> ApplyReport {
    let mut report = ApplyReport::default();

    if dev.caps.onboard_profiles && dev.kind == DeviceKind::Mouse {
        let wanted = if cfg.software_control { OnboardMode::Host } else { OnboardMode::Onboard };
        if dev.read_onboard_mode().ok() != Some(wanted) {
            report.step("modo", dev.set_onboard_mode(wanted));
        }
    }
    let live_ok = dev.kind != DeviceKind::Mouse || !dev.caps.onboard_profiles || cfg.software_control;

    if live_ok {
        if let Some(dpi) = cfg.dpi {
            report.step("DPI", dev.set_dpi(dpi));
        }
        if let Some(hz) = cfg.report_rate_hz {
            report.step("polling", dev.set_report_rate(hz));
        }
    }
    if let Some(wheel) = cfg.wheel {
        if dev.caps.hires_wheel {
            report.step("rueda", dev.set_wheel(wheel));
        }
    }
    if let Some(b) = cfg.brightness {
        report.step("brillo", dev.set_brightness(b));
    }
    if dev.has(crate::hidpp::feature::DISABLE_KEYS_BY_USAGE) && !cfg.disabled_keys.is_empty() {
        report.step("teclas desactivadas", dev.set_disabled_keys(&cfg.disabled_keys));
    }

    // Lighting
    if live_ok {
        for zone in &dev.caps.color_led_zones {
            if let Some(effect) = cfg.zones.get(&zone.index) {
                report.step(&format!("luz {}", zone.name()), dev.set_color_led(zone, effect));
            }
        }
    }
    let wants_rgb = cfg.per_key.is_some() || !cfg.clusters.is_empty();
    if wants_rgb {
        report.step("control RGB", dev.claim_rgb());
    }
    if let Some(per_key) = &cfg.per_key {
        if !dev.caps.per_key_zones.is_empty() {
            let keys: Vec<_> = per_key.keys.iter().map(|(k, c)| (*k, *c)).collect();
            report.step("RGB por tecla", dev.set_per_key(per_key.base, &keys));
        }
    } else {
        for zone in &dev.caps.rgb_clusters {
            if let Some(effect) = cfg.clusters.get(&zone.index) {
                report.step(&format!("efecto {}", zone.name()), dev.set_rgb_cluster(zone, effect));
            }
        }
    }
    report
}

/// Apply only what differs between `prev` (what the device already has) and
/// `next`. With no `prev`, everything is applied. Used for live preview.
pub fn apply_changes(dev: &LogiDevice, prev: Option<&DeviceConfig>, next: &DeviceConfig) -> ApplyReport {
    let Some(prev) = prev else { return apply(dev, next) };
    if prev.software_control != next.software_control {
        return apply(dev, next);
    }
    let mut report = ApplyReport::default();
    let live_ok = dev.kind != DeviceKind::Mouse || !dev.caps.onboard_profiles || next.software_control;
    if live_ok && prev.dpi != next.dpi {
        if let Some(dpi) = next.dpi {
            report.step("DPI", dev.set_dpi(dpi));
        }
    }
    if live_ok && prev.report_rate_hz != next.report_rate_hz {
        if let Some(hz) = next.report_rate_hz {
            report.step("polling", dev.set_report_rate(hz));
        }
    }
    if prev.wheel != next.wheel {
        if let Some(w) = next.wheel {
            report.step("rueda", dev.set_wheel(w));
        }
    }
    if prev.brightness != next.brightness {
        if let Some(b) = next.brightness {
            report.step("brillo", dev.set_brightness(b));
        }
    }
    if prev.disabled_keys != next.disabled_keys && dev.has(crate::hidpp::feature::DISABLE_KEYS_BY_USAGE) {
        report.step("teclas desactivadas", dev.set_disabled_keys(&next.disabled_keys));
    }
    if live_ok {
        for zone in &dev.caps.color_led_zones {
            let (a, b) = (prev.zones.get(&zone.index), next.zones.get(&zone.index));
            if a != b {
                if let Some(effect) = b {
                    report.step(&format!("luz {}", zone.name()), dev.set_color_led(zone, effect));
                }
            }
        }
    }
    if prev.per_key != next.per_key || (next.per_key.is_none() && prev.clusters != next.clusters) {
        report.step("control RGB", dev.claim_rgb());
        if let Some(per_key) = &next.per_key {
            let keys: Vec<_> = per_key.keys.iter().map(|(k, c)| (*k, *c)).collect();
            report.step("RGB por tecla", dev.set_per_key(per_key.base, &keys));
        } else {
            for zone in &dev.caps.rgb_clusters {
                if let Some(effect) = next.clusters.get(&zone.index) {
                    report.step(&format!("efecto {}", zone.name()), dev.set_rgb_cluster(zone, effect));
                }
            }
        }
    }
    report
}
