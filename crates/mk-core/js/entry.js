// SPDX-License-Identifier: AGPL-3.0-or-later
// Part of MKUltra. Bridge between MKUltra's embedded QuickJS engine and the
// OpenMouse driver collections (https://github.com/OpenMouse-Project,
// AGPL-3.0-or-later): mouse-protocol and keyboard-protocol are bundled
// unmodified; this file supplies the browser APIs they expect (WebHID,
// timers, TextDecoder...) on top of native functions provided by Rust.
//
// Native side (installed by Rust before this bundle runs):
//   __native.open(h)                      -> opens the interface's collections
//   __native.close(h)
//   __native.write(h, reportId, bytes)    -> output report
//   __native.sendFeature(h, reportId, bytes)
//   __native.getFeature(h, reportId)      -> bytes (report id stripped)
//   __native.log(text)
// Rust drives the event loop: it delivers input reports with
// __mk.deliver(h, reportId, bytes), fires timers with __mk.tick(), and polls
// awaits the promises returned by __mk.open/status/call/close.

import * as mouse from "../../../vendor/mouse-protocol/src/drivers/index.ts";
import * as keyboard from "../../../vendor/keyboard-protocol/src/drivers/index.ts";

const native = globalThis.__native;
const log = (...a) => native.log(a.map((x) => (typeof x === "string" ? x : safeJson(x))).join(" "));

// ------------------------------------------------------------------ timers

let timerSeq = 1;
const timers = new Map(); // id -> { due, fn, args, every }
const now = () => Date.now();

globalThis.setTimeout = (fn, ms = 0, ...args) => {
  const id = timerSeq++;
  timers.set(id, { due: now() + Math.max(0, +ms || 0), fn, args, every: 0 });
  return id;
};
globalThis.setInterval = (fn, ms = 0, ...args) => {
  const id = timerSeq++;
  const every = Math.max(1, +ms || 0);
  timers.set(id, { due: now() + every, fn, args, every });
  return id;
};
globalThis.clearTimeout = (id) => void timers.delete(id);
globalThis.clearInterval = globalThis.clearTimeout;
// Drivers written for the browser call window.setTimeout / document.hidden.
globalThis.window ??= globalThis;
globalThis.self ??= globalThis;
globalThis.document ??= { hidden: false, visibilityState: "visible", addEventListener() {}, removeEventListener() {} };
globalThis.queueMicrotask ??= (fn) => Promise.resolve().then(fn);
globalThis.performance ??= { now: () => now(), timeOrigin: now() };

// ------------------------------------------------------------ misc browser

globalThis.console = { log, info: log, warn: log, error: log, debug: () => {} };

class TextDecoderShim {
  constructor(label = "utf-8") {
    this.encoding = String(label).toLowerCase().replace("utf8", "utf-8");
  }
  decode(input) {
    if (!input) return "";
    const b = input instanceof Uint8Array ? input : ArrayBuffer.isView(input) ? new Uint8Array(input.buffer, input.byteOffset, input.byteLength) : new Uint8Array(input);
    if (this.encoding === "utf-16le" || this.encoding === "utf-16") {
      let s = "";
      for (let i = 0; i + 1 < b.length; i += 2) s += String.fromCharCode(b[i] | (b[i + 1] << 8));
      return s;
    }
    if (this.encoding === "ascii" || this.encoding === "latin1" || this.encoding === "iso-8859-1" || this.encoding === "windows-1252") {
      let s = "";
      for (const c of b) s += String.fromCharCode(c);
      return s;
    }
    let s = "";
    for (let i = 0; i < b.length; ) {
      const c = b[i++];
      if (c < 0x80) s += String.fromCharCode(c);
      else if (c < 0xe0) s += String.fromCharCode(((c & 0x1f) << 6) | (b[i++] & 0x3f));
      else if (c < 0xf0) s += String.fromCharCode(((c & 0x0f) << 12) | ((b[i++] & 0x3f) << 6) | (b[i++] & 0x3f));
      else {
        const cp = ((c & 0x07) << 18) | ((b[i++] & 0x3f) << 12) | ((b[i++] & 0x3f) << 6) | (b[i++] & 0x3f);
        s += String.fromCodePoint(cp);
      }
    }
    return s;
  }
}
class TextEncoderShim {
  get encoding() {
    return "utf-8";
  }
  encode(str = "") {
    const out = [];
    for (const ch of String(str)) {
      let cp = ch.codePointAt(0);
      if (cp < 0x80) out.push(cp);
      else if (cp < 0x800) out.push(0xc0 | (cp >> 6), 0x80 | (cp & 0x3f));
      else if (cp < 0x10000) out.push(0xe0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
      else out.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 0x3f), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
    }
    return new Uint8Array(out);
  }
}
globalThis.TextDecoder ??= TextDecoderShim;
globalThis.TextEncoder ??= TextEncoderShim;
globalThis.crypto ??= {
  getRandomValues(arr) {
    for (let i = 0; i < arr.length; i++) arr[i] = Math.floor(Math.random() * 256);
    return arr;
  },
};
globalThis.structuredClone ??= (v) => deepClone(v);
function deepClone(v) {
  if (v === null || typeof v !== "object") return v;
  if (ArrayBuffer.isView(v)) return v.slice();
  if (v instanceof ArrayBuffer) return v.slice(0);
  if (v instanceof Map) return new Map([...v].map(([k, x]) => [deepClone(k), deepClone(x)]));
  if (v instanceof Set) return new Set([...v].map(deepClone));
  if (v instanceof Date) return new Date(v.getTime());
  if (Array.isArray(v)) return v.map(deepClone);
  const o = {};
  for (const k of Object.keys(v)) o[k] = deepClone(v[k]);
  return o;
}
class EventShim {
  constructor(type, init = {}) {
    this.type = type;
    Object.assign(this, init);
  }
}
globalThis.Event ??= EventShim;

// ------------------------------------------------------------------ WebHID

function toBytes(data) {
  if (data instanceof ArrayBuffer) return Array.from(new Uint8Array(data));
  if (ArrayBuffer.isView(data)) return Array.from(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
  return Array.from(data ?? []);
}

class NativeHidDevice {
  constructor(desc) {
    this._h = desc.handle;
    this.vendorId = desc.vendorId;
    this.productId = desc.productId;
    this.productName = desc.productName ?? "";
    this.collections = desc.collections ?? [];
    this.opened = false;
    this._listeners = new Set();
    this._handlers = { inputreport: null };
  }
  get oninputreport() {
    return this._handlers.inputreport;
  }
  set oninputreport(fn) {
    this._handlers.inputreport = fn;
  }
  async open() {
    if (this.opened) return;
    native.open(this._h);
    this.opened = true;
  }
  async close() {
    if (!this.opened) return;
    native.close(this._h);
    this.opened = false;
  }
  async forget() {
    await this.close();
  }
  async sendReport(reportId, data) {
    this._need();
    native.write(this._h, reportId, toBytes(data));
  }
  async sendFeatureReport(reportId, data) {
    this._need();
    native.sendFeature(this._h, reportId, toBytes(data));
  }
  async receiveFeatureReport(reportId) {
    this._need();
    const bytes = native.getFeature(this._h, reportId);
    return new DataView(Uint8Array.from(bytes).buffer);
  }
  addEventListener(type, fn) {
    if (type === "inputreport" && fn) this._listeners.add(fn);
  }
  removeEventListener(type, fn) {
    if (type === "inputreport") this._listeners.delete(fn);
  }
  dispatchEvent() {
    return true;
  }
  _need() {
    if (!this.opened) throw new Error("The HID device is not open.");
  }
  _deliver(reportId, bytes) {
    const event = { type: "inputreport", device: this, reportId, data: new DataView(Uint8Array.from(bytes).buffer) };
    for (const fn of [...this._listeners]) {
      try {
        typeof fn === "function" ? fn(event) : fn.handleEvent?.(event);
      } catch (e) {
        log("inputreport listener failed:", String(e?.stack ?? e));
      }
    }
    try {
      this._handlers.inputreport?.(event);
    } catch (e) {
      log("oninputreport failed:", String(e?.stack ?? e));
    }
  }
}

// Every interface on the bus, so drivers that look for sibling interfaces
// (receivers, docks) through navigator.hid.getDevices() can find them.
let known = new Map(); // handle -> NativeHidDevice
const hidListeners = { connect: new Set(), disconnect: new Set() };
const navigatorShim = globalThis.navigator ?? {};
navigatorShim.userAgent ??= "MKUltra (QuickJS)";
navigatorShim.hid = {
  async getDevices() {
    return [...known.values()];
  },
  async requestDevice() {
    return [...known.values()];
  },
  addEventListener(type, fn) {
    hidListeners[type]?.add(fn);
  },
  removeEventListener(type, fn) {
    hidListeners[type]?.delete(fn);
  },
};
globalThis.navigator = navigatorShim;

// ----------------------------------------------------------------- results

function safeJson(value) {
  const seen = new WeakSet();
  return JSON.stringify(value, (key, v) => {
    if (typeof v === "bigint") return Number(v);
    if (typeof v === "function") return undefined;
    if (v instanceof Map) return Object.fromEntries(v);
    if (v instanceof Set) return [...v];
    if (ArrayBuffer.isView(v) && !(v instanceof DataView)) return Array.from(v);
    if (v instanceof DataView || v instanceof ArrayBuffer) return undefined;
    if (v && typeof v === "object") {
      if (seen.has(v)) return undefined;
      seen.add(v);
      if (typeof v.vendorId === "number" && typeof v.sendReport === "function") return undefined; // HIDDevice
    }
    return v;
  });
}

/** Run an async step; the promise always resolves to a JSON envelope. */
function run(promiseFactory) {
  return Promise.resolve()
    .then(promiseFactory)
    .then(
      (value) => safeJson({ ok: true, value: value === undefined ? null : value }),
      (error) => safeJson({ ok: false, error: String(error?.message ?? error) }),
    );
}

// ------------------------------------------------------------------ registry

const registries = [
  { kind: "mouse", lib: mouse },
  { kind: "keyboard", lib: keyboard },
];

function bestDriver(device) {
  let best = null;
  for (const { kind, lib } of registries) {
    for (const driver of lib.DEVICE_DRIVERS) {
      let ok = false;
      try {
        ok = driver.supports(device);
      } catch {
        ok = false;
      }
      if (!ok) continue;
      let score = 0;
      try {
        score = driver.score(device);
      } catch {}
      if (!best || score > best.score) best = { kind, driver, score, lib };
    }
  }
  return best;
}

const clients = new Map(); // handle -> { client, kind, lib }

function methodsOf(client) {
  const names = new Set();
  for (let p = Object.getPrototypeOf(client); p && p !== Object.prototype; p = Object.getPrototypeOf(p)) {
    for (const name of Object.getOwnPropertyNames(p)) {
      if (name !== "constructor" && typeof client[name] === "function" && !name.startsWith("_")) names.add(name);
    }
  }
  return [...names].sort();
}

globalThis.__mk = {
  /** Replace the list of interfaces on the bus (descriptors from Rust). */
  setDevices(json) {
    const list = JSON.parse(json);
    const next = new Map();
    for (const desc of list) {
      const existing = known.get(desc.handle);
      next.set(desc.handle, existing ?? new NativeHidDevice(desc));
    }
    for (const [h, dev] of known) {
      if (!next.has(h)) for (const fn of hidListeners.disconnect) fn({ device: dev });
    }
    for (const [h, dev] of next) {
      if (!known.has(h)) for (const fn of hidListeners.connect) fn({ device: dev });
    }
    known = next;
  },
  /** Which OpenMouse driver claims this interface, if any (no I/O). */
  match(handle) {
    const dev = known.get(handle);
    if (!dev) return "null";
    const best = bestDriver(dev);
    return best ? safeJson({ kind: best.kind, brand: best.driver.brand, score: best.score }) : "null";
  },
  open(handle) {
    return run(async () => {
      const dev = known.get(handle);
      if (!dev) throw new Error("unknown interface");
      const best = bestDriver(dev);
      if (!best) throw new Error("no OpenMouse driver for this interface");
      const client = best.driver.create(dev);
      if (!client) throw new Error("the driver refused this interface");
      if (typeof client.open === "function") await client.open();
      else await dev.open();
      clients.set(handle, { client, kind: best.kind, lib: best.lib });
      let brand = best.driver.brand;
      try {
        brand = best.lib.deviceBrand?.(client) ?? brand;
      } catch {}
      return { kind: best.kind, brand, methods: methodsOf(client) };
    });
  },
  status(handle) {
    return run(async () => {
      const c = clients.get(handle);
      if (!c) throw new Error("not open");
      if (typeof c.client.readStatus !== "function") return null;
      return await c.client.readStatus();
    });
  },
  call(handle, method, argsJson) {
    return run(async () => {
      const c = clients.get(handle);
      if (!c) throw new Error("not open");
      const fn = c.client[method];
      if (typeof fn !== "function") throw new Error(`the driver has no ${method}()`);
      return await fn.apply(c.client, JSON.parse(argsJson || "[]"));
    });
  },
  close(handle) {
    return run(async () => {
      const c = clients.get(handle);
      clients.delete(handle);
      if (c && typeof c.client.close === "function") await c.client.close();
      else await known.get(handle)?.close();
    });
  },
  deliver(handle, reportId, bytes) {
    known.get(handle)?._deliver(reportId, bytes);
  },
  /** Fire due timers; returns ms until the next one, or -1 when none. */
  tick() {
    const t = now();
    for (const [id, timer] of [...timers]) {
      if (timer.due > t || !timers.has(id)) continue;
      if (timer.every) timer.due = t + timer.every;
      else timers.delete(id);
      try {
        timer.fn(...timer.args);
      } catch (e) {
        log("timer failed:", String(e?.stack ?? e));
      }
    }
    let next = -1;
    for (const timer of timers.values()) {
      const d = Math.max(0, timer.due - now());
      if (next < 0 || d < next) next = d;
    }
    return next;
  },
  drivers() {
    return safeJson(registries.map(({ kind, lib }) => ({ kind, brands: [...new Set(lib.DEVICE_DRIVERS.map((d) => d.brand))] })));
  },
};
