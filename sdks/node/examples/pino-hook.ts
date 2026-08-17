/**
 * Capturing an application's existing `pino` output.
 *
 * ```text
 * node examples/pino-hook.ts
 * ```
 *
 * Attached once at startup, after which every `pino` record in the process is
 * recorded as well as printed. There is nothing else to change: no call sites,
 * no wrappers.
 */

import pino from "pino";

import { Raqeebah } from "../src/index.ts";
import { pinoStream } from "../src/hooks/pino.ts";
import { config } from "./common.ts";

const raqeebah = await Raqeebah.connect(config());

const logger = pino(
  { level: "info" },
  pino.multistream([
    // The application's own output, untouched. The Raqeebah stream composes
    // beside it rather than replacing it.
    { stream: process.stdout, level: "info" },

    // **Point this at your own output only.** The Rust `tracing` layer earned
    // this warning the hard way: an unfiltered hook captures every library in
    // the process, including the HTTP stack this SDK sends over, and delivering
    // those records emits more of them — a loop that outruns the sender.
    //
    // pino makes it harder to fall into, because libraries do not log through
    // your logger unless you hand it to them. The trap that remains is stderr:
    // `DefaultReporter` reports delivery trouble there, so an application piping
    // its stderr into pino would queue a warning about the server being down for
    // the server that is down. Supply a Reporter that writes somewhere else.
    { stream: pinoStream(raqeebah), level: "info" },
  ]),
);

// Fields become the event's metadata; `msg` becomes its message. A record with
// no message at all is stored as its rendered fields rather than as an empty
// line, and pino's numeric level is stored as its label.
logger.info({ rows: 18_204, source: "ledger" }, "gathered yesterday's rows");
logger.warn({ retries: 3 }, "the billing API is slow");
logger.info({ batches: 1 });
logger.debug("this one is below the level and never arrives");

// Everything lands on the *ambient* run — the one `connect` opened — because a
// logger is built once for the process and has no run of its own.
console.log(`captured against run ${raqeebah.runId}`);

// Hooks record without waiting: a stream's `write` is synchronous and cannot
// await a commit, so it hands the event to the worker and returns. That makes a
// flush before exit matter more here than anywhere else — a line logged a
// microsecond ago may not be in the buffer yet.
await raqeebah.shutdown(5_000);
