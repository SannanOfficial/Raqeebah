/**
 * Capturing an application's existing `winston` output.
 *
 * ```ts
 * import winston from "winston";
 * import { RaqeebahTransport } from "@raqeebah/sdk/winston";
 *
 * const logger = winston.createLogger({
 *   transports: [
 *     new winston.transports.Console(),
 *     new RaqeebahTransport(raqeebah),
 *   ],
 * });
 * ```
 *
 * Winston allows many transports, so this one composes beside the application's
 * own rather than replacing it — unlike Rust's `log` hook, which has to capture
 * without printing because `log` permits exactly one logger per process.
 *
 * Records attach to the ambient run — the one created at `connect` — because a
 * logger is built once for the process and has no run of its own.
 *
 * `winston-transport` is an optional peer dependency: importing
 * `@raqeebah/sdk` does not pull it in, exactly as `track` and `run` need no
 * Cargo feature in Rust.
 */

import TransportStream from "winston-transport";

import type { Raqeebah } from "../client.ts";
import { LOG, type Metadata } from "../event.ts";
import type { RunState } from "../run.ts";
import type { Worker } from "../worker.ts";

export class RaqeebahTransport extends TransportStream {
  private readonly ambient: RunState;
  private readonly worker: Worker;

  constructor(raqeebah: Raqeebah, options?: TransportStream.TransportStreamOptions) {
    super(options);
    this.ambient = raqeebah.ambientState();
    this.worker = raqeebah.ingestWorker();
  }

  override log(info: unknown, next: () => void): void {
    // Winston's contract: emit `logged` and call `next` promptly. Recording is
    // detached — the commit happens a moment later, on the next turn of the
    // loop — so neither the logging call nor winston's pipeline waits on disk.
    setImmediate(() => this.emit("logged", info));

    const fields = own(info);

    // `message` may be any value once a format has been through it, and
    // `Symbol.for('message')` holds whatever the formatter rendered. Neither is
    // reliably a string, so anything that is not one is stored as JSON rather
    // than as "[object Object]".
    const raw = fields.message;
    const message = typeof raw === "string" ? raw : JSON.stringify(raw ?? fields);
    delete fields.message;

    this.worker.recordDetached(this.ambient.message(LOG, message, fields));

    next();
  }
}

/**
 * Winston's `info` carries its level and rendered message under symbol keys as
 * well as string ones. Only the enumerable string keys are copied: the symbols
 * duplicate `level` and `message`, and JSON cannot carry them anyway.
 */
function own(info: unknown): Metadata {
  if (info === null || typeof info !== "object") return { message: String(info) };
  return { ...(info as Metadata) };
}
