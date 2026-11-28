// SPDX-License-Identifier: AGPL-3.0-or-later
// Bundles the OpenMouse drivers (vendor/mouse-protocol, vendor/keyboard-protocol)
// plus MKUltra's bridge into one script for the embedded QuickJS engine.
// Output: crates/mk-core/js/openmouse.bundle.js (committed, so building
// MKUltra itself does not need Node).
//
//   node build.mjs            the bundle
//   MARK=1 node build.mjs     openmouse.marked.js, with a timing marker after
//                             every module (see examples/js_bench.rs)
import { build } from "esbuild";
import { existsSync, readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const vendor = resolve(here, "../../../vendor");
const marking = process.env.MARK === "1";

// The drivers import their own package by name ("@openmouse/protocol/ryunix").
// Map every export of both packages to its TypeScript source in vendor/.
function packageMap(dir) {
  const pkg = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  const map = new Map();
  for (const [sub, target] of Object.entries(pkg.exports ?? {})) {
    const file = typeof target === "string" ? target : target.import ?? target.default;
    if (!file) continue;
    const src = join(dir, file.replace(/^\.\/dist\//, "src/").replace(/\.js$/, ".ts"));
    const alt = src.replace(/\.ts$/, ".js");
    map.set(sub === "." ? pkg.name : `${pkg.name}/${sub.replace(/^\.\//, "")}`, existsSync(src) ? src : alt);
  }
  return map;
}
const aliases = new Map([...packageMap(join(vendor, "mouse-protocol")), ...packageMap(join(vendor, "keyboard-protocol"))]);
const openmouseAliases = {
  name: "openmouse-aliases",
  setup(b) {
    b.onResolve({ filter: /^@openmouse\// }, (args) => {
      const path = aliases.get(args.path);
      return path ? { path } : { errors: [{ text: `unknown OpenMouse export ${args.path}` }] };
    });
  },
};

// Load-time patches. QuickJS is an interpreter: top-level code that V8 runs
// in milliseconds can take far longer here. Each patch only defers work to
// first use and must match exactly, so an upstream change fails the build
// instead of silently shipping an unpatched or mis-patched driver.
const PATCHES = {
  // Builds ~1600 button-combo names at load (38 s in QuickJS): build on first use.
  "mouse-protocol/src/drivers/utechsmart/hid.ts": (text) => {
    const start = text.indexOf("const BUTTON_OPTIONS = new Map<string, UtechsmartVenusButtonAction>();");
    const endMarker = "\nfunction hasConfigCollection(";
    const end = text.indexOf(endMarker);
    if (start < 0 || end < start) throw new Error("UtechSmart patch no longer matches upstream");
    const init = text.slice(start, end).replace("const BUTTON_OPTIONS = ", "const BUTTON_OPTIONS = ").trimEnd();
    const lazy =
      "let BUTTON_OPTIONS_CACHE: Map<string, UtechsmartVenusButtonAction> | null = null;\n" +
      "function buttonOptionsMap(): Map<string, UtechsmartVenusButtonAction> {\n" +
      "  if (BUTTON_OPTIONS_CACHE) return BUTTON_OPTIONS_CACHE;\n" +
      init.replace(/^/gm, "  ") +
      "\n  BUTTON_OPTIONS_CACHE = BUTTON_OPTIONS;\n  return BUTTON_OPTIONS;\n}\n";
    const rest = text.slice(end).replace(/BUTTON_OPTIONS\./g, "buttonOptionsMap().");
    if (!/buttonOptionsMap\(\)\./.test(rest)) throw new Error("UtechSmart patch found no uses");
    return text.slice(0, start) + lazy + rest;
  },
};

const sources = {
  name: "openmouse-sources",
  setup(b) {
    b.onLoad({ filter: /vendor[\\/].*\.(ts|js)$/ }, async (args) => {
      const rel = args.path.split(/vendor[\\/]/)[1].replace(/\\/g, "/");
      let text = await readFile(args.path, "utf8");
      const patch = PATCHES[rel];
      if (patch) text = patch(text);
      if (marking) text += `\n;globalThis.__mark?.(${JSON.stringify(rel)});`;
      return { contents: text, loader: args.path.endsWith(".ts") ? "ts" : "js" };
    });
  },
};

const result = await build({
  plugins: [openmouseAliases, sources],
  entryPoints: ["entry.js"],
  bundle: true,
  format: "iife",
  platform: "neutral",
  target: "es2022",
  outfile: marking ? "openmouse.marked.js" : "openmouse.bundle.js",
  minify: true,
  legalComments: "eof",
  banner: {
    js: "/* MKUltra OpenMouse bundle. Drivers: OpenMouse Project mouse-protocol and keyboard-protocol (AGPL-3.0-or-later), https://github.com/OpenMouse-Project. Bridge: MKUltra (AGPL-3.0-or-later). */",
  },
  // The packages list side-effect files by their dist/ path; we build from src/.
  ignoreAnnotations: true,
  logLevel: "error",
});
const applied = Object.keys(PATCHES).length;
console.log(`${marking ? "openmouse.marked.js" : "openmouse.bundle.js"} written (${applied} patch${applied === 1 ? "" : "es"})`, result.errors.length ? result.errors : "");
