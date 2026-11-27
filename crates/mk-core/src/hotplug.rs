// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! USB/Bluetooth hot-plug notifications for HID interfaces.
//!
//! Uses `CM_Register_Notification` (cfgmgr32), which needs no window and works
//! both in the user session and in a LocalSystem service. The callback only
//! signals; callers rescan the bus themselves.

use std::sync::mpsc::Sender;
use std::sync::Mutex;

use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Register_Notification, CM_Unregister_Notification, CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CR_SUCCESS,
    HCMNOTIFICATION,
};

/// GUID_DEVINTERFACE_HID {4D1E55B2-F16F-11CF-88CB-001111000030}
const GUID_DEVINTERFACE_HID: GUID = GUID::from_u128(0x4d1e55b2_f16f_11cf_88cb_001111000030);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Arrived,
    Removed,
}

/// Keeps the registration alive; dropping it stops the notifications.
pub struct Watcher {
    handle: HCMNOTIFICATION,
    _ctx: Box<Mutex<Sender<Change>>>,
}

// The handle is only used to unregister.
unsafe impl Send for Watcher {}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            CM_Unregister_Notification(self.handle);
        }
    }
}

unsafe extern "system" fn callback(
    _h: HCMNOTIFICATION,
    context: *const core::ffi::c_void,
    action: CM_NOTIFY_ACTION,
    _data: *const CM_NOTIFY_EVENT_DATA,
    _size: u32,
) -> u32 {
    let tx = &*(context as *const Mutex<Sender<Change>>);
    let change = match action {
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => Some(Change::Arrived),
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => Some(Change::Removed),
        _ => None,
    };
    if let (Some(c), Ok(tx)) = (change, tx.lock()) {
        let _ = tx.send(c);
    }
    0
}

/// Start watching HID interface arrivals/removals. Each event is sent to `tx`.
pub fn watch(tx: Sender<Change>) -> Option<Watcher> {
    let ctx = Box::new(Mutex::new(tx));
    let mut filter: CM_NOTIFY_FILTER = Default::default();
    filter.cbSize = std::mem::size_of::<CM_NOTIFY_FILTER>() as u32;
    filter.FilterType = CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE;
    filter.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_HID;
    let mut handle: HCMNOTIFICATION = std::ptr::null_mut();
    let r = unsafe {
        CM_Register_Notification(&filter, &*ctx as *const Mutex<Sender<Change>> as *const core::ffi::c_void, Some(callback), &mut handle)
    };
    if r == CR_SUCCESS {
        Some(Watcher { handle, _ctx: ctx })
    } else {
        log::warn!("CM_Register_Notification failed: {r}");
        None
    }
}
