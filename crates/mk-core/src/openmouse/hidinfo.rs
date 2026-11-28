// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Every HID interface on the bus, described the way WebHID describes a
//! `HIDDevice`: one entry per USB/Bluetooth interface, with its top-level
//! collections and the report ids/sizes each declares. The OpenMouse drivers
//! pick their device by exactly this shape.
//!
//! Windows lists one HID path per top-level collection; they are grouped
//! back per interface here, and the report layout is read from each path's
//! preparsed descriptor (`HidP_*`).

use std::collections::BTreeMap;
use std::ffi::CString;

use hidapi::HidApi;
use serde::Serialize;
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_Feature, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetValueCaps, HidP_Input, HidP_Output,
    HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_VALUE_CAPS,
};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReportItem {
    #[serde(rename = "reportSize")]
    pub report_size: u16,
    #[serde(rename = "reportCount")]
    pub report_count: u16,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReportInfo {
    #[serde(rename = "reportId")]
    pub report_id: u8,
    pub items: Vec<ReportItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Collection {
    #[serde(rename = "usagePage")]
    pub usage_page: u16,
    pub usage: u16,
    #[serde(rename = "inputReports")]
    pub input_reports: Vec<ReportInfo>,
    #[serde(rename = "outputReports")]
    pub output_reports: Vec<ReportInfo>,
    #[serde(rename = "featureReports")]
    pub feature_reports: Vec<ReportInfo>,
    pub children: Vec<()>,
    /// OS path of this collection (Windows opens collections separately).
    #[serde(skip)]
    pub path: CString,
    /// Byte lengths including the report-id byte, as Windows wants them.
    #[serde(skip)]
    pub input_len: u16,
    #[serde(skip)]
    pub output_len: u16,
    #[serde(skip)]
    pub feature_len: u16,
}

impl Collection {
    /// The OS hands keyboards and mice to its own input stack: those
    /// collections cannot be read by applications.
    pub fn is_protected(&self) -> bool {
        self.usage_page == 0x01 && matches!(self.usage, 0x02 | 0x06 | 0x07)
    }
    /// Reports carry no id byte (only report id 0 is declared).
    pub fn unnumbered(&self) -> bool {
        let all = self.input_reports.iter().chain(&self.output_reports).chain(&self.feature_reports);
        all.clone().count() > 0 && all.into_iter().all(|r| r.report_id == 0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum InputKind {
    Mouse,
    Keyboard,
}

#[derive(Debug, Clone, Serialize)]
pub struct HidInterface {
    /// Stable id for this run (assigned by the caller).
    pub handle: u32,
    #[serde(rename = "vendorId")]
    pub vendor_id: u16,
    #[serde(rename = "productId")]
    pub product_id: u16,
    #[serde(rename = "productName")]
    pub product_name: String,
    #[serde(skip)]
    pub manufacturer: String,
    #[serde(skip)]
    pub interface: i32,
    #[serde(skip)]
    pub serial: String,
    pub collections: Vec<Collection>,
}

impl HidInterface {
    /// Identity across rescans.
    pub fn key(&self) -> String {
        format!("{:04x}:{:04x}:{}:{}", self.vendor_id, self.product_id, self.interface, self.serial)
    }
    /// Whether this interface carries a standard pointer or keyboard
    /// collection, i.e. it is (part of) a mouse or a keyboard.
    pub fn input_kind(&self) -> Option<InputKind> {
        let has = |page: u16, usage: u16| self.collections.iter().any(|c| c.usage_page == page && c.usage == usage);
        if has(0x01, 0x02) {
            Some(InputKind::Mouse)
        } else if has(0x01, 0x06) {
            Some(InputKind::Keyboard)
        } else {
            None
        }
    }
}

fn wide(path: &CString) -> Vec<u16> {
    path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect()
}

struct Layout {
    caps: HIDP_CAPS,
    input: Vec<ReportInfo>,
    output: Vec<ReportInfo>,
    feature: Vec<ReportInfo>,
}

/// Read a collection's report layout from its preparsed descriptor.
fn read_layout(path: &CString) -> Option<Layout> {
    let w = wide(path);
    unsafe {
        // Access 0: allowed even on collections the OS owns (mouse/keyboard).
        let h = CreateFileW(w.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut pp = 0isize;
        let ok = HidD_GetPreparsedData(h, &mut pp);
        CloseHandle(h);
        if !ok {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        HidP_GetCaps(pp, &mut caps);
        let counts = [
            (HidP_Input, caps.NumberInputButtonCaps, caps.NumberInputValueCaps),
            (HidP_Output, caps.NumberOutputButtonCaps, caps.NumberOutputValueCaps),
            (HidP_Feature, caps.NumberFeatureButtonCaps, caps.NumberFeatureValueCaps),
        ];
        let mut out: Vec<Vec<ReportInfo>> = Vec::new();
        for (kind, nb, nv) in counts {
            out.push(reports(pp, kind, nb, nv));
        }
        HidD_FreePreparsedData(pp);
        let feature = out.pop().unwrap_or_default();
        let output = out.pop().unwrap_or_default();
        let input = out.pop().unwrap_or_default();
        Some(Layout { caps, input, output, feature })
    }
}

unsafe fn reports(pp: isize, kind: HIDP_REPORT_TYPE, nb: u16, nv: u16) -> Vec<ReportInfo> {
    let mut by_id: BTreeMap<u8, Vec<ReportItem>> = BTreeMap::new();
    if nb > 0 {
        let mut len = nb;
        let mut buf: Vec<HIDP_BUTTON_CAPS> = vec![std::mem::zeroed(); nb as usize];
        if HidP_GetButtonCaps(kind, buf.as_mut_ptr(), &mut len, pp) >= 0 {
            for c in &buf[..len as usize] {
                let count = if c.IsRange {
                    let r = c.Anonymous.Range;
                    (r.UsageMax.saturating_sub(r.UsageMin) + 1).max(1)
                } else {
                    1
                };
                by_id.entry(c.ReportID).or_default().push(ReportItem { report_size: 1, report_count: count });
            }
        }
    }
    if nv > 0 {
        let mut len = nv;
        let mut buf: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); nv as usize];
        if HidP_GetValueCaps(kind, buf.as_mut_ptr(), &mut len, pp) >= 0 {
            for c in &buf[..len as usize] {
                by_id.entry(c.ReportID).or_default().push(ReportItem { report_size: c.BitSize, report_count: c.ReportCount.max(1) });
            }
        }
    }
    by_id.into_iter().map(|(report_id, items)| ReportInfo { report_id, items }).collect()
}

/// Every HID interface currently on the bus, collections and reports
/// included. Handles are 0; the caller assigns stable ones.
pub fn scan_interfaces(api: &HidApi) -> Vec<HidInterface> {
    let mut groups: BTreeMap<(u16, u16, i32, String), HidInterface> = BTreeMap::new();
    for d in api.device_list() {
        let serial = d.serial_number().unwrap_or("").to_string();
        let key = (d.vendor_id(), d.product_id(), d.interface_number(), serial.clone());
        let iface = groups.entry(key).or_insert_with(|| HidInterface {
            handle: 0,
            vendor_id: d.vendor_id(),
            product_id: d.product_id(),
            product_name: d.product_string().unwrap_or("").to_string(),
            manufacturer: d.manufacturer_string().unwrap_or("").to_string(),
            interface: d.interface_number(),
            serial,
            collections: Vec::new(),
        });
        let path = d.path().to_owned();
        if iface.collections.iter().any(|c| c.path == path) {
            continue;
        }
        let (input, output, feature, caps) = match read_layout(&path) {
            Some(l) => (l.input, l.output, l.feature, Some(l.caps)),
            None => (Vec::new(), Vec::new(), Vec::new(), None),
        };
        iface.collections.push(Collection {
            usage_page: d.usage_page(),
            usage: d.usage(),
            input_reports: input,
            output_reports: output,
            feature_reports: feature,
            children: Vec::new(),
            path,
            input_len: caps.map(|c| c.InputReportByteLength).unwrap_or(0),
            output_len: caps.map(|c| c.OutputReportByteLength).unwrap_or(0),
            feature_len: caps.map(|c| c.FeatureReportByteLength).unwrap_or(0),
        });
    }
    groups.into_values().collect()
}
