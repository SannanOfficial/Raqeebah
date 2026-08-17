// Both module formats have to actually load. A dual build is easy to get subtly
// wrong — a wrong `exports` condition, a `.d.cts` that was never emitted — and
// the failure only shows up in someone else's application.
import { createRequire } from "node:module";
import assert from "node:assert/strict";

const require = createRequire(import.meta.url);

const esm = await import("../dist/index.js");
assert.equal(typeof esm.Raqeebah.connect, "function", "ESM entry");
assert.equal(typeof esm.RaqeebahError, "function", "ESM error export");

const cjs = require("../dist/index.cjs");
assert.equal(typeof cjs.Raqeebah.connect, "function", "CJS entry");

assert.equal(typeof (await import("../dist/hooks/pino.js")).pinoStream, "function");
assert.equal(typeof require("../dist/hooks/pino.cjs").pinoStream, "function");
assert.equal(
  typeof (await import("../dist/hooks/winston.js")).RaqeebahTransport,
  "function",
);
assert.equal(typeof require("../dist/hooks/winston.cjs").RaqeebahTransport, "function");

// The core entry must not drag in the optional peer dependency.
const bundled = require("node:fs").readFileSync("dist/index.cjs", "utf8");
assert.ok(
  !bundled.includes("winston-transport"),
  "importing @raqeebah/sdk must not require winston-transport",
);

console.log("smoke: ESM and CJS entries load, and the core pulls in no peer dependency");
