// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! HID++ transport over hidapi.
//!
//! On Windows every top-level HID collection is its own device path, so one
//! HID++ interface shows up as two paths: the short-report collection
//! (report 0x10) and the long-report collection (report 0x11). Replies can
//! land on either, so a reader thread runs on each path and funnels frames
//! into one queue. Requests always go out as long reports when the long
//! collection exists.
//!
//! Several processes (the service and the GUI) may share a device at once.
//! HID++ echoes the 4-bit software id of each request in its reply, so every
//! process uses its own id and ignores replies that are not addressed to it.

use std::collections::VecDeque;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::error::{HidppError, Result};

pub const REPORT_SHORT: u8 = 0x10;
pub const REPORT_LONG: u8 = 0x11;
pub const SHORT_LEN: usize = 7;
pub const LONG_LEN: usize = 20;

/// Software ids used by the different MKUltra processes.
pub mod swid {
    pub const SERVICE: u8 = 0x0B;
    pub const GUI: u8 = 0x0C;
    pub const CLI: u8 = 0x0D;
    pub const AGENT: u8 = 0x0E;
}

const NOTIFICATION_BACKLOG: usize = 256;

pub struct Transport {
    writer: Mutex<HidDevice>,
    write_long: bool,
    rx: Mutex<Receiver<Vec<u8>>>,
    notifications: Mutex<VecDeque<Vec<u8>>>,
    stop: Arc<AtomicBool>,
    readers: Mutex<Vec<JoinHandle<()>>>,
    pub sw_id: u8,
    pub label: String,
    /// Serialises request/response pairs from this process.
    pub(crate) io_lock: Mutex<()>,
}

impl Transport {
    /// Open the given collection paths. `long_path` is used for writes when
    /// present, otherwise `short_path`.
    pub fn open(
        api: &HidApi,
        short_path: Option<&CString>,
        long_path: Option<&CString>,
        listen_paths: &[Option<&CString>],
        sw_id: u8,
        label: String,
    ) -> Result<Self> {
        let write_path = long_path.or(short_path).ok_or(HidppError::NoInterface)?;
        let writer = api.open_path(write_path)?;
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let mut readers = Vec::new();
        for path in [short_path, long_path].into_iter().chain(listen_paths.iter().copied()).flatten() {
            let device = api.open_path(path)?;
            readers.push(spawn_reader(device, tx.clone(), stop.clone()));
        }
        Ok(Self {
            writer: Mutex::new(writer),
            write_long: long_path.is_some(),
            rx: Mutex::new(rx),
            notifications: Mutex::new(VecDeque::new()),
            stop,
            readers: Mutex::new(readers),
            sw_id: sw_id & 0x0f,
            label,
            io_lock: Mutex::new(()),
        })
    }

    pub fn supports_long(&self) -> bool {
        self.write_long
    }

    /// Send one HID++ 2.0 request and wait for its reply. Returns the reply's
    /// parameter bytes (everything after the function byte).
    pub fn request(&self, index: u8, feature: u8, function: u8, params: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        let _guard = self.io_lock.lock().unwrap();
        self.drain_to_notifications();
        let fn_byte = ((function & 0x0f) << 4) | self.sw_id;
        let mut frame = if self.write_long { vec![0u8; LONG_LEN] } else { vec![0u8; SHORT_LEN] };
        frame[0] = if self.write_long { REPORT_LONG } else { REPORT_SHORT };
        frame[1] = index;
        frame[2] = feature;
        frame[3] = fn_byte;
        let room = frame.len() - 4;
        if params.len() > room {
            return Err(HidppError::ParamsTooLong(params.len()));
        }
        frame[4..4 + params.len()].copy_from_slice(params);
        self.writer.lock().unwrap().write(&frame)?;

        let deadline = Instant::now() + timeout;
        let rx = self.rx.lock().unwrap();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let report = match rx.recv_timeout(left) {
                Ok(r) => r,
                Err(RecvTimeoutError::Timeout) => return Err(HidppError::Timeout { feature, function }),
                Err(RecvTimeoutError::Disconnected) => return Err(HidppError::Disconnected),
            };
            if report.len() < 4 || report[1] != index {
                self.push_notification(report);
                continue;
            }
            let id = report[0];
            // HID++ 2.0 error: [id, index, 0xFF, feature, fnByte, code]
            if (id == REPORT_SHORT || id == REPORT_LONG) && report[2] == 0xff && report[3] == feature && report[4] == fn_byte {
                return Err(HidppError::Device(report.get(5).copied().unwrap_or(0)));
            }
            // HID++ 1.0 error (receiver says the slot is empty, etc.)
            if id == REPORT_SHORT && report[2] == 0x8f && report[3] == feature && report[4] == fn_byte {
                return Err(HidppError::Receiver(report.get(5).copied().unwrap_or(0)));
            }
            if report[2] == feature && report[3] == fn_byte {
                return Ok(report[4..].to_vec());
            }
            self.push_notification(report);
        }
    }

    fn drain_to_notifications(&self) {
        let rx = self.rx.lock().unwrap();
        while let Ok(report) = rx.try_recv() {
            self.push_notification(report);
        }
    }

    fn push_notification(&self, report: Vec<u8>) {
        // Replies addressed to other processes are not notifications.
        if report.len() >= 4 && (report[0] == REPORT_SHORT || report[0] == REPORT_LONG) {
            let sw = report[3] & 0x0f;
            if sw != 0 && !matches!(report[2], 0x40 | 0x41 | 0x8f | 0xff) {
                return;
            }
        }
        let mut queue = self.notifications.lock().unwrap();
        if queue.len() >= NOTIFICATION_BACKLOG {
            queue.pop_front();
        }
        queue.push_back(report);
    }

    /// Take every unsolicited frame (device arrival, key events, ...) seen so far.
    pub fn take_notifications(&self) -> Vec<Vec<u8>> {
        if let Ok(_guard) = self.io_lock.try_lock() {
            self.drain_to_notifications();
        }
        self.notifications.lock().unwrap().drain(..).collect()
    }

    /// Block up to `timeout` for the next unsolicited frame.
    pub fn wait_notification(&self, timeout: Duration) -> Option<Vec<u8>> {
        if let Some(n) = self.notifications.lock().unwrap().pop_front() {
            return Some(n);
        }
        let _guard = self.io_lock.lock().unwrap();
        let rx = self.rx.lock().unwrap();
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(report) => {
                    // Replies to other processes carry a non-zero software id.
                    let is_reply = report.len() >= 4 && report[3] & 0x0f != 0 && !matches!(report[2], 0x40 | 0x41 | 0x8f | 0xff);
                    if !is_reply {
                        return Some(report);
                    }
                }
                Err(_) => return None,
            }
        }
    }

    pub fn is_alive(&self) -> bool {
        !self.readers.lock().unwrap().iter().all(|r| r.is_finished())
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for reader in self.readers.lock().unwrap().drain(..) {
            let _ = reader.join();
        }
    }
}

fn spawn_reader(device: HidDevice, tx: Sender<Vec<u8>>, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        while !stop.load(Ordering::SeqCst) {
            match device.read_timeout(&mut buf, 100) {
                Ok(0) => continue,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    })
}
