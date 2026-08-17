/**
 * Capturing an application's existing `pino` output.
 *
 * Attached once at startup, after which every record through that logger is sent
 * to Raqeebah as well as printed. There is nothing else to change: no call
 * sites, no wrappers.
 *
 * ```ts
 * import pino from "pino";
 * import { pinoStream } from "@raqeebah/sdk/pino";
 *
 * const logger = pino(
 *   pino.multistream([
 *     { stream: process.stdout },
 *     { stream: pinoStream(raqeebah) },
 *   ]),
 * );
 * ```
 *
 * This is the composable hook, the counterpart of Rust's `tracing` layer: it
 * sits *beside* the application's own destination rather than replacing it.
 *
 * Records attach to the ambient run — the one created at `connect` — because a
 * logger is built once for the process and has no run of its own.
 *
 * Like Rust's hooks, this records without waiting for the commit: a `Writable`'s
 * `write` cannot await, and blocking there would stall the application to store
 * a log line. A `flush` before exit is what covers the difference; without one,
 * the last few lines can be lost even with durable buffering.
 */

import { Writable } from "node:stream";

import type { Raqeebah } from "../client.ts";
import { LOG, type Metadata } from "../event.ts";

/**
 * pino writes its level as a number. Rust's layer stores a readable level
 * string, and someone reading the dashboard is looking for `warn`, not `40` —
 * so the label replaces the number rather than sitting beside it.
 */
const LEVELS: Record<number, string> = {
  10: "trace",
  20: "debug",
  30: "info",
  40: "warn",
  50: "error",
  60: "fatal",
};

/** A pino destination that records every line against the ambient run. */
export function pinoStream(raqeebah: Raqeebah): Writable {
  const ambient = raqeebah.ambientState();
  const worker = raqeebah.ingestWorker();

  // pino writes whole lines, but a stream is entitled to deliver them in any
  // chunking it likes. Anything after the last newline is held until the rest
  // of that line arrives.
  let remainder = "";

  const record = (line: string): void => {
    const fields = parse(line);

    const msg = fields.msg;
    delete fields.msg;
    if (typeof fields.level === "number" && LEVELS[fields.level]) {
      fields.level = LEVELS[fields.level];
    }

    // A record need not carry a message — it may be nothing but structured
    // fields. Rendering the fields keeps it readable rather than storing an
    // empty line, and rendering them *after* the normalisation above means the
    // message and the metadata agree with each other.
    const message = typeof msg === "string" ? msg : JSON.stringify(fields);

    worker.recordDetached(ambient.message(LOG, message, fields));
  };

  const drain = (final: boolean): void => {
    for (;;) {
      const newline = remainder.indexOf("\n");
      if (newline === -1) break;
      const line = remainder.slice(0, newline);
      remainder = remainder.slice(newline + 1);
      if (line.trim().length > 0) record(line);
    }
    if (final && remainder.trim().length > 0) {
      record(remainder);
      remainder = "";
    }
  };

  return new Writable({
    // pino hands over strings; re-encoding them to Buffers only to decode them
    // again here would be work for nothing.
    decodeStrings: false,
    write(chunk: unknown, _encoding, callback) {
      remainder +=
        typeof chunk === "string" ? chunk : Buffer.from(chunk as Uint8Array).toString("utf8");
      drain(false);
      callback();
    },
    final(callback) {
      drain(true);
      callback();
    },
  });
}

/**
 * A line pino did not write as JSON is still evidence.
 *
 * Storing it as the message beats dropping it: whatever produced it was pointed
 * at this destination on purpose, and a silent gap in the register is the one
 * outcome an audit tool must not produce.
 */
function parse(line: string): Metadata {
  try {
    const parsed = JSON.parse(line) as unknown;
    if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) {
      return { ...(parsed as Metadata) };
    }
  } catch {
    /* not JSON */
  }
  return { msg: line };
}
