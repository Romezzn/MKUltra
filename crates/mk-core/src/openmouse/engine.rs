// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Copyright (C) 2026 MKUltra contributors.

//! Embedded JavaScript engine (QuickJS) running the OpenMouse driver bundle.
//!
//! The bundle (`js/openmouse.bundle.js`, built from vendor/ by `js/build.mjs`)
//! holds every OpenMouse mouse and keyboard driver unmodified, plus a bridge
//! that implements WebHID on top of the native functions installed here.
//! One `Engine` lives on one thread; it is not `Send`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use rquickjs::{Context, Function, Object, Promise, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::hidinfo::HidInterface;

const BUNDLE: &str = include_str!("../../js/openmouse.bundle.js");

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("motor JS: {0}")]
    Js(String),
    #[error("{0}")]
    Driver(String),
    #[error("el dispositivo no respondió a tiempo")]
    Timeout,
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Which OpenMouse driver claims an interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverMatch {
    pub kind: String,
    pub brand: String,
    pub score: i32,
}

/// What `open` reports about a connected client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenInfo {
    pub kind: String,
    pub brand: String,
    pub methods: Vec<String>,
}

struct Input {
    handle: u32,
    report_id: u8,
    data: Vec<u8>,
}

struct Opened {
    /// (collection index, write handle)
    writers: Vec<(usize, HidDevice)>,
    stop: Arc<AtomicBool>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

struct Io {
    api: HidApi,
    ifaces: HashMap<u32, HidInterface>,
    open: HashMap<u32, Opened>,
    input_tx: Sender<Input>,
    last_error: String,
}

impl Io {
    fn open(&mut self, h: u32) -> std::result::Result<(), String> {
        if self.open.contains_key(&h) {
            return Ok(());
        }
        let iface = self.ifaces.get(&h).ok_or("interfaz desconocida")?;
        let stop = Arc::new(AtomicBool::new(false));
        let mut writers = Vec::new();
        let mut last = String::new();
        for (idx, col) in iface.collections.iter().enumerate() {
            if col.is_protected() {
                continue; // Windows owns pointer/keyboard collections
            }
            let writer = match self.api.open_path(&col.path) {
                Ok(d) => d,
                Err(e) => {
                    last = e.to_string();
                    continue;
                }
            };
            // A second handle for reading, so writes never wait behind a read.
            if let Ok(reader) = self.api.open_path(&col.path) {
                let tx = self.input_tx.clone();
                let stop = stop.clone();
                let unnumbered = col.unnumbered();
                let len = (col.input_len as usize).max(65);
                std::thread::Builder::new()
                    .name(format!("om-read-{h}-{idx}"))
                    .spawn(move || {
                        let mut buf = vec![0u8; len];
                        while !stop.load(Ordering::SeqCst) {
                            match reader.read_timeout(&mut buf, 100) {
                                Ok(0) => {}
                                Ok(n) => {
                                    let (report_id, data) = if unnumbered { (0, buf[..n].to_vec()) } else { (buf[0], buf[1..n].to_vec()) };
                                    if tx.send(Input { handle: h, report_id, data }).is_err() {
                                        break;
                                    }
                                }
                                Err(_) => break, // unplugged
                            }
                        }
                    })
                    .ok();
            }
            writers.push((idx, writer));
        }
        if writers.is_empty() {
            return Err(if last.is_empty() { "no hay colecciones que se puedan abrir".into() } else { last });
        }
        self.open.insert(h, Opened { writers, stop });
        Ok(())
    }

    /// Writers ordered so the collection declaring `report_id` goes first.
    fn route(&self, h: u32, report_id: u8, feature: bool) -> std::result::Result<Vec<(usize, &HidDevice)>, String> {
        let iface = self.ifaces.get(&h).ok_or("interfaz desconocida")?;
        let opened = self.open.get(&h).ok_or("el dispositivo no está abierto")?;
        let declares = |idx: usize| {
            let c = &iface.collections[idx];
            let list = if feature { &c.feature_reports } else { &c.output_reports };
            list.iter().any(|r| r.report_id == report_id)
        };
        let mut v: Vec<(usize, &HidDevice)> = opened.writers.iter().map(|(i, d)| (*i, d)).collect();
        v.sort_by_key(|(i, _)| !declares(*i));
        Ok(v)
    }

    fn frame(&self, h: u32, idx: usize, report_id: u8, data: &[u8], feature: bool) -> Vec<u8> {
        let col = &self.ifaces[&h].collections[idx];
        let want = if feature { col.feature_len } else { col.output_len } as usize;
        let mut f = Vec::with_capacity(want.max(data.len() + 1));
        f.push(report_id);
        f.extend_from_slice(data);
        if want > f.len() {
            f.resize(want, 0);
        }
        f
    }

    fn write(&mut self, h: u32, report_id: u8, data: &[u8], feature: bool) -> std::result::Result<(), String> {
        let route = self.route(h, report_id, feature)?;
        let mut last = String::from("ninguna colección aceptó el informe");
        for (idx, dev) in route {
            let frame = self.frame(h, idx, report_id, data, feature);
            let r = if feature { dev.send_feature_report(&frame) } else { dev.write(&frame).map(|_| ()) };
            match r {
                Ok(()) => return Ok(()),
                Err(e) => last = e.to_string(),
            }
        }
        Err(last)
    }

    fn get_feature(&mut self, h: u32, report_id: u8) -> std::result::Result<Vec<u8>, String> {
        let route = self.route(h, report_id, true)?;
        let mut last = String::from("ninguna colección respondió");
        for (idx, dev) in route {
            let col = &self.ifaces[&h].collections[idx];
            let mut buf = vec![0u8; (col.feature_len as usize).max(65)];
            buf[0] = report_id;
            match dev.get_feature_report(&mut buf) {
                Ok(n) if n > 0 => return Ok(buf[1..n].to_vec()),
                Ok(_) => last = "informe vacío".into(),
                Err(e) => last = e.to_string(),
            }
        }
        Err(last)
    }
}

pub struct Engine {
    _rt: Runtime,
    ctx: Context,
    io: Rc<RefCell<Io>>,
    input_rx: Receiver<Input>,
}

fn js_err(ctx: &rquickjs::Ctx<'_>, e: rquickjs::Error) -> EngineError {
    if let rquickjs::Error::Exception = e {
        let v = ctx.catch();
        if let Some(ex) = v.as_exception() {
            return EngineError::Js(format!("{}{}", ex.message().unwrap_or_default(), ex.stack().map(|s| format!("\n{s}")).unwrap_or_default()));
        }
        return EngineError::Js(format!("{v:?}"));
    }
    EngineError::Js(e.to_string())
}

impl Engine {
    pub fn new() -> Result<Self> {
        let rt = Runtime::new().map_err(|e| EngineError::Js(e.to_string()))?;
        rt.set_max_stack_size(4 * 1024 * 1024);
        rt.set_memory_limit(512 * 1024 * 1024);
        let ctx = Context::full(&rt).map_err(|e| EngineError::Js(e.to_string()))?;
        let (input_tx, input_rx) = channel();
        let api = HidApi::new().map_err(|e| EngineError::Driver(e.to_string()))?;
        let io = Rc::new(RefCell::new(Io { api, ifaces: HashMap::new(), open: HashMap::new(), input_tx, last_error: String::new() }));

        ctx.with(|ctx| -> Result<()> {
            let native = Object::new(ctx.clone()).map_err(|e| js_err(&ctx, e))?;
            macro_rules! set {
                ($name:expr, $f:expr $(,)?) => {{
                    let f = $f.map_err(|e| EngineError::Js(e.to_string()))?;
                    native.set($name, f).map_err(|e| EngineError::Js(e.to_string()))
                }};
            }
            let io1 = io.clone();
            set!("open", Function::new(ctx.clone(), move |h: u32| -> String { io1.borrow_mut().open(h).err().unwrap_or_default() }))?;
            let io2 = io.clone();
            set!("close", Function::new(ctx.clone(), move |h: u32| { io2.borrow_mut().open.remove(&h); }))?;
            let io3 = io.clone();
            set!(
                "write",
                Function::new(ctx.clone(), move |h: u32, id: u8, data: Vec<u8>| -> String { io3.borrow_mut().write(h, id, &data, false).err().unwrap_or_default() }),
            )?;
            let io4 = io.clone();
            set!(
                "sendFeature",
                Function::new(ctx.clone(), move |h: u32, id: u8, data: Vec<u8>| -> String { io4.borrow_mut().write(h, id, &data, true).err().unwrap_or_default() }),
            )?;
            let io5 = io.clone();
            set!(
                "getFeature",
                Function::new(ctx.clone(), move |h: u32, id: u8| -> Option<Vec<u8>> {
                    let mut io = io5.borrow_mut();
                    match io.get_feature(h, id) {
                        Ok(v) => Some(v),
                        Err(e) => {
                            io.last_error = e;
                            None
                        }
                    }
                }),
            )?;
            let io6 = io.clone();
            set!("lastError", Function::new(ctx.clone(), move || -> String { io6.borrow().last_error.clone() }))?;
            set!("log", Function::new(ctx.clone(), |text: String| log::debug!("[openmouse] {text}")))?;
            ctx.globals().set("__native", native).map_err(|e| js_err(&ctx, e))?;
            // The bundle expects throwing natives; wrap the error-returning ones.
            ctx.eval::<(), _>(
                r#"(() => {
                    const n = globalThis.__native;
                    const chk = (r) => { if (r) throw new Error(r); };
                    const raw = { open: n.open, write: n.write, sendFeature: n.sendFeature, getFeature: n.getFeature };
                    n.open = (h) => chk(raw.open(h));
                    n.write = (h, id, b) => chk(raw.write(h, id, b));
                    n.sendFeature = (h, id, b) => chk(raw.sendFeature(h, id, b));
                    n.getFeature = (h, id) => { const r = raw.getFeature(h, id); if (r == null) throw new Error(n.lastError()); return r; };
                })()"#,
            )
            .map_err(|e| js_err(&ctx, e))?;
            ctx.eval::<(), _>(BUNDLE).map_err(|e| js_err(&ctx, e))?;
            Ok(())
        })?;
        Ok(Self { _rt: rt, ctx, io, input_rx })
    }

    /// Replace the interfaces the drivers can see. Interfaces that are gone
    /// are closed.
    pub fn set_interfaces(&mut self, list: &[HidInterface]) -> Result<()> {
        {
            let mut io = self.io.borrow_mut();
            io.ifaces = list.iter().map(|i| (i.handle, i.clone())).collect();
            let alive: Vec<u32> = io.ifaces.keys().copied().collect();
            io.open.retain(|h, _| alive.contains(h));
            let _ = io.api.refresh_devices();
        }
        let json = serde_json::to_string(list).unwrap_or_else(|_| "[]".into());
        self.ctx.with(|ctx| -> Result<()> {
            let mk: Object = ctx.globals().get("__mk").map_err(|e| js_err(&ctx, e))?;
            let f: Function = mk.get("setDevices").map_err(|e| js_err(&ctx, e))?;
            f.call::<_, ()>((json,)).map_err(|e| js_err(&ctx, e))
        })
    }

    /// The OpenMouse driver that would handle this interface (no I/O).
    pub fn driver_for(&self, handle: u32) -> Option<DriverMatch> {
        self.ctx
            .with(|ctx| -> rquickjs::Result<String> {
                let mk: Object = ctx.globals().get("__mk")?;
                let f: Function = mk.get("match")?;
                f.call((handle,))
            })
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    /// Every brand the bundled drivers cover, per kind.
    pub fn brands(&self) -> Vec<(String, Vec<String>)> {
        #[derive(Deserialize)]
        struct Entry {
            kind: String,
            brands: Vec<String>,
        }
        self.ctx
            .with(|ctx| -> rquickjs::Result<String> {
                let mk: Object = ctx.globals().get("__mk")?;
                let f: Function = mk.get("drivers")?;
                f.call(())
            })
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Entry>>(&s).ok())
            .map(|v| v.into_iter().map(|e| (e.kind, e.brands)).collect())
            .unwrap_or_default()
    }

    /// Call `__mk.<name>(args...)` and drive the event loop until its promise settles.
    fn run(&mut self, name: &str, handle: u32, extra: Option<(String, String)>, timeout: Duration) -> Result<Value> {
        let rx = &self.input_rx;
        self.ctx.with(|ctx| -> Result<Value> {
            let mk: Object = ctx.globals().get("__mk").map_err(|e| js_err(&ctx, e))?;
            let f: Function = mk.get(name).map_err(|e| js_err(&ctx, e))?;
            let deliver: Function = mk.get("deliver").map_err(|e| js_err(&ctx, e))?;
            let tick: Function = mk.get("tick").map_err(|e| js_err(&ctx, e))?;
            let promise: Promise = match &extra {
                Some((method, args)) => f.call((handle, method.clone(), args.clone())),
                None => f.call((handle,)),
            }
            .map_err(|e| js_err(&ctx, e))?;
            let deadline = Instant::now() + timeout;
            loop {
                match promise.finish::<String>() {
                    Ok(json) => {
                        let v: Value = serde_json::from_str(&json).map_err(|e| EngineError::Js(e.to_string()))?;
                        return if v["ok"].as_bool() == Some(true) {
                            Ok(v["value"].clone())
                        } else {
                            Err(EngineError::Driver(v["error"].as_str().unwrap_or("error del driver").to_string()))
                        };
                    }
                    Err(rquickjs::Error::WouldBlock) => {}
                    Err(e) => return Err(js_err(&ctx, e)),
                }
                let mut got = false;
                while let Ok(i) = rx.try_recv() {
                    deliver.call::<_, ()>((i.handle, i.report_id, i.data)).map_err(|e| js_err(&ctx, e))?;
                    got = true;
                }
                let next: f64 = tick.call(()).map_err(|e| js_err(&ctx, e))?;
                if got || next == 0.0 {
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err(EngineError::Timeout);
                }
                let wait = if next < 0.0 { 20.0 } else { next.min(20.0) };
                if let Ok(i) = rx.recv_timeout(Duration::from_micros((wait * 1000.0) as u64)) {
                    deliver.call::<_, ()>((i.handle, i.report_id, i.data)).map_err(|e| js_err(&ctx, e))?;
                }
            }
        })
    }

    /// Open the interface with its OpenMouse driver.
    pub fn open(&mut self, handle: u32) -> Result<OpenInfo> {
        let v = self.run("open", handle, None, Duration::from_secs(15))?;
        serde_json::from_value(v).map_err(|e| EngineError::Js(e.to_string()))
    }

    /// The driver's `readStatus()` (null when the driver has none).
    pub fn status(&mut self, handle: u32) -> Result<Value> {
        self.run("status", handle, None, Duration::from_secs(15))
    }

    /// Call a driver method, e.g. `setDpi(1600)`.
    pub fn call(&mut self, handle: u32, method: &str, args: Value) -> Result<Value> {
        let args = if args.is_array() { args } else { Value::Array(vec![args]) };
        self.run("call", handle, Some((method.to_string(), args.to_string())), Duration::from_secs(15))
    }

    pub fn close(&mut self, handle: u32) {
        let _ = self.run("close", handle, None, Duration::from_secs(3));
        self.io.borrow_mut().open.remove(&handle);
    }

    /// Feed input reports and timers while idle (drivers that listen for
    /// notifications between calls).
    pub fn pump(&mut self) {
        let rx = &self.input_rx;
        let _ = self.ctx.with(|ctx| -> rquickjs::Result<()> {
            let mk: Object = ctx.globals().get("__mk")?;
            let deliver: Function = mk.get("deliver")?;
            let tick: Function = mk.get("tick")?;
            while let Ok(i) = rx.try_recv() {
                deliver.call::<_, ()>((i.handle, i.report_id, i.data))?;
            }
            tick.call::<_, f64>(())?;
            Ok(())
        });
    }
}
