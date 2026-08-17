/**
 * Where delivery problems go, and where events wait meanwhile.
 *
 * ```text
 * node examples/delivery-health.ts
 * ```
 *
 * Nothing in this file is about whether a `log` call succeeded — those resolve
 * as soon as the event is committed to the buffer, and they almost always
 * succeed. This is about the other half: a background loop trying to hand those
 * events to a server that may be slow, throttling, or gone.
 *
 * To see the interesting callbacks, stop the server while this is running, or
 * point `RAQEEBAH_SERVER` at a port with nothing on it.
 */

import {
  Raqeebah,
  RaqeebahError,
  type Buffering,
  type Reporter,
  type ServerError,
  type Trouble,
} from "../src/index.ts";
import { config } from "./common.ts";

/**
 * A `Reporter` that says everything out loud.
 *
 * The default is `DefaultReporter`, which writes to stderr. An application with
 * its own operational channel — a metric, an alert, a dead-man's switch —
 * supplies one of these instead.
 *
 * Every method is called from the sender loop while the application runs, so
 * none of them should block. Printing and bumping a counter are both fine.
 */
class Printer implements Reporter {
  problems = 0;

  private note(message: string): void {
    this.problems += 1;
    console.log(`[raqeebah] ${message}`);
  }

  /** The buffer itself failed — a full disk, a permissions change. The sender stops after this. */
  bufferFailed(message: string): void {
    this.note(`the buffer failed: ${message}`);
  }

  /**
   * One event the server will never accept, dropped so the queue can move. The
   * alternative is a single malformed event wedging everything behind it.
   */
  discarded(error: ServerError): void {
    this.note(`dropped one event the server refused: ${error.message}`);
  }

  /**
   * Events dropped to keep the buffer inside its age and size bounds — not a
   * failure, but it costs events, so it is never silent.
   */
  evicted(count: number): void {
    this.note(`${count} event(s) evicted to keep the buffer bounded`);
  }

  /** Delivery has started failing. Called once per episode, not per attempt, so this is safe to page on. */
  failing(trouble: Trouble, message: string): void {
    const what =
      trouble === "throttled"
        ? // "Too fast", not "wrong". Events stay buffered and go out as the
          // bucket refills, so a throttled sender is still lossless.
          "the server is throttling this service"
        : "the server cannot be reached";
    this.note(`${what}: ${message}`);
  }

  /** The other end of `failing`, after a quiet period. */
  recovered(): void {
    this.note("buffered events are being delivered again");
  }

  /**
   * The credential was refused. No amount of retrying fixes a wrong or revoked
   * key, so the sender stops and the buffered events are kept.
   */
  fatal(error: ServerError): void {
    this.note(`this service's credentials were rejected: ${error.message}`);
  }

  /**
   * The *sender* did not finish inside `shutdown`'s timeout.
   *
   * Not the same event as a `flush_timeout` error, which is what you get back
   * when the buffer itself has not drained in time. That one is thrown to the
   * caller and never arrives here; this one has nobody left to return to,
   * because the process is on its way out.
   */
  flushTimeout(timeoutMs: number): void {
    this.note(`a ${timeoutMs}ms flush timed out; unsent events stay buffered`);
  }
}

const reporter = new Printer();

// Where unsent events wait. Durable is the default and the reason the whole
// design exists: an outage or a crash delays delivery rather than losing it. The
// SDK writes `{service_id}.db` inside this directory.
const buffering: Buffering = { kind: "durable", dir: ".raqeebah-example" };

// `{ kind: "inMemory" }` is the other choice, for a process that genuinely may
// not write beside itself — a read-only container, a function runtime. It costs
// the guarantee outright: unsent events die with the process, not delayed but
// gone. It is not a way to avoid deciding where the file goes.

const raqeebah = await Raqeebah.connect({ ...config(buffering), reporter });

for (let n = 1; n <= 200; n++) {
  await raqeebah.log(`event ${n} of 200`);
}

// A deliberately impatient flush. It is bounded on purpose: a process must not
// hang on its way out because the monitoring server is down, so what has not
// drained stays buffered and goes out on the next start.
try {
  await raqeebah.flush(50);
  console.log("everything drained within 50ms");
} catch (e) {
  if (e instanceof RaqeebahError && e.kind === "flush_timeout") {
    console.log(
      `50ms was not enough; ${e.pending} event(s) are still buffered and will keep`,
    );
  } else {
    console.log(`flush failed: ${(e as Error).message}`);
  }
}

// `flush` is repeatable — the sender keeps running after it. `shutdown` flushes
// and then stops the sender, and calling it twice is harmless.
//
// It throws the same `flush_timeout` when the drain does not finish, which is
// exactly what happens when the server is down — the case this example is about.
// Worth catching rather than letting it end the process: the events are safe on
// disk, and "we could not deliver these yet" is not a crash.
try {
  await raqeebah.shutdown(10_000);
  console.log("everything recorded has reached the server");
} catch (e) {
  if (e instanceof RaqeebahError && e.kind === "flush_timeout") {
    console.log(
      `gave up after 10s with ${e.pending} event(s) still buffered; ` +
        "they are on disk and the next start delivers them",
    );
  } else {
    throw e;
  }
}

console.log(`${reporter.problems} delivery problem(s) reported`);
