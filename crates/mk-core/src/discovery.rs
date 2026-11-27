// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Receiver product ids from the OpenMouse device catalogues
// (AGPL-3.0-or-later). See NOTICE.md.

//! Finds HID++ capable Logitech devices on the HID bus.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Arc;

use hidapi::HidApi;

use crate::hidpp::LogiDevice;
use crate::transport::Transport;

pub const LOGITECH_VID: u16 = 0x046d;
/// HID++ vendor usage pages: 0xFF00 on receivers and most mice, 0xFF43 on
/// newer keyboards and Bluetooth-era devices.
const HIDPP_PAGES: [u16; 2] = [0xff00, 0xff43];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceInfo {
    pub product_id: u16,
    pub interface: i32,
    pub product: String,
    pub short_path: Option<CString>,
    pub long_path: Option<CString>,
    pub dj_path: Option<CString>,
    /// Very-long (0x12) collection: read-only for us, but replies and
    /// notifications may arrive on it.
    pub vlong_path: Option<CString>,
}

impl InterfaceInfo {
    /// A receiver exposes a DJ collection (usage 4) next to its HID++ ones.
    pub fn is_receiver(&self) -> bool {
        self.dj_path.is_some() || is_known_receiver(self.product_id)
    }
    pub fn id(&self) -> String {
        format!("{:04x}:{}", self.product_id, self.interface)
    }
}

pub fn is_known_receiver(pid: u16) -> bool {
    matches!(
        pid,
        0xc52b | 0xc532 | 0xc534 | 0xc539 | 0xc53a | 0xc53d | 0xc53f | 0xc541 | 0xc543 | 0xc545 | 0xc547 | 0xc548 | 0xc54d
    )
}

/// List HID++ interfaces currently on the bus.
pub fn list_interfaces(api: &HidApi) -> Vec<InterfaceInfo> {
    let mut groups: BTreeMap<(u16, i32), InterfaceInfo> = BTreeMap::new();
    for d in api.device_list() {
        if d.vendor_id() != LOGITECH_VID || !HIDPP_PAGES.contains(&d.usage_page()) {
            continue;
        }
        let entry = groups.entry((d.product_id(), d.interface_number())).or_insert_with(|| InterfaceInfo {
            product_id: d.product_id(),
            interface: d.interface_number(),
            product: d.product_string().unwrap_or_default().to_string(),
            short_path: None,
            long_path: None,
            dj_path: None,
            vlong_path: None,
        });
        let path = d.path().to_owned();
        match (d.usage_page(), d.usage()) {
            (0xff00, 0x01) => entry.short_path = Some(path),
            (0xff00, 0x02) | (0xff43, 0x0602) => entry.long_path = Some(path),
            (0xff00, 0x04) => entry.dj_path = Some(path),
            (0xff43, 0x0604) => entry.vlong_path = Some(path),
            _ => {}
        }
    }
    groups.into_values().filter(|g| g.short_path.is_some() || g.long_path.is_some()).collect()
}

/// Open one interface and connect to every HID++ 2.0 device behind it.
pub fn connect_interface(api: &HidApi, info: &InterfaceInfo, sw_id: u8) -> Vec<LogiDevice> {
    let transport = match Transport::open(api, info.short_path.as_ref(), info.long_path.as_ref(), &[info.dj_path.as_ref(), info.vlong_path.as_ref()], sw_id, info.id()) {
        Ok(t) => Arc::new(t),
        Err(e) => {
            log::warn!("open {} failed: {e}", info.id());
            return Vec::new();
        }
    };
    let mut found = Vec::new();
    if info.is_receiver() {
        for slot in 1..=6u8 {
            match LogiDevice::connect(transport.clone(), slot, info.product_id, true) {
                Ok(dev) => found.push(dev),
                Err(e) => log::debug!("{} slot {slot}: {e}", info.id()),
            }
        }
    } else {
        match LogiDevice::connect(transport.clone(), 0xff, info.product_id, false) {
            Ok(dev) => found.push(dev),
            Err(e) => log::debug!("{} direct: {e}", info.id()),
        }
    }
    found
}

/// Discover every reachable device.
pub fn discover(api: &HidApi, sw_id: u8) -> Vec<LogiDevice> {
    list_interfaces(api).iter().flat_map(|i| connect_interface(api, i, sw_id)).collect()
}
