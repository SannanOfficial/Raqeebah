/**
 * The queue that owns the buffer.
 *
 * `node:sqlite` is synchronous, so writing an event from wherever the logging
 * call happened would put a transaction on the event loop once per line. This
 * batches instead: a record is queued, a commit is scheduled for the next turn
 * of the loop, and everything that arrived meanwhile goes into one transaction.
 *
 * That is what lets `log().await` mean *the event is committed* rather than
 * *the event has been handed off* — the promise resolves only after the
 * transaction commits.
 *
 * Rust does this with a dedicated thread and a channel, because `rusqlite` is
 * blocking and would stall an executor thread. The reason does not apply here;
 * the ordering guarantee it buys does, and is preserved: records are committed
 * in the order they were queued, so every event produced before a `flush` is
 * already in the buffer by the time the flush begins.
 */

import type { EventBuffer } from "./buffer.ts";
import { RaqeebahError } from "./error.ts";
import type { Event } from "./event.ts";

/** How long the flush loop waits between checks of the pending count. */
const FLUSH_POLL_MS = 25;

/**
 * The most events folded into one transaction. High enough that a burst
 * amortises the commit, low enough that the callers at the front of it are not
 * kept waiting on the ones behind.
 */
const MAX_COMMIT_BATCH = 256;

interface Queued {
  event: Event;
  resolve: () => void;
  reject: (error: unknown) => void;
}

export class Worker {
  private readonly buffer: EventBuffer;
  private queue: Queued[] = [];
  private scheduled = false;

  constructor(buffer: EventBuffer) {
    this.buffer = buffer;
  }

  /** Persists one event and resolves when it is safe. */
  record(event: Event): Promise<void> {
    return new Promise((resolve, reject) => {
      this.queue.push({ event, resolve, reject });
      this.schedule();
    });
  }

  /**
   * Records without waiting for the commit.
   *
   * For the logging hooks. A pino destination's `write` and a winston
   * transport's `log` are synchronous and are called from wherever the logging
   * statement was — they cannot await, and blocking there would stall the
   * application to write a log line. The event is still committed; the caller
   * simply does not learn when.
   */
  recordDetached(event: Event): void {
    this.queue.push({ event, resolve: noop, reject: noop });
    this.schedule();
  }

  /**
   * Waits for the sender to clear the buffer.
   *
   * Bounded, deliberately: a process must not hang on its way out because the
   * monitoring server is down. What is still buffered stays buffered and goes on
   * the next start.
   */
  async flush(timeoutMs: number): Promise<void> {
    // Everything queued before this call is committed first, so the flush
    // cannot observe a buffer that is missing events produced before it.
    this.commitPending();

    const deadline = Date.now() + timeoutMs;

    for (;;) {
      const pending = this.buffer.pending();
      if (pending === 0) return;
      if (Date.now() >= deadline) throw RaqeebahError.flushTimeout(pending);
      await sleep(FLUSH_POLL_MS);
    }
  }

  private schedule(): void {
    if (this.scheduled) return;
    this.scheduled = true;
    // `setImmediate`, not `queueMicrotask`. A microtask would run before the
    // loop gets a turn, so an application logging in a tight loop would starve
    // its own I/O — including the sender that is meant to be draining these
    // very events.
    setImmediate(() => this.commitPending());
  }

  private commitPending(): void {
    this.scheduled = false;

    while (this.queue.length > 0) {
      const batch = this.queue.splice(0, MAX_COMMIT_BATCH);
      this.commit(batch);
    }
  }

  /**
   * One transaction, then one answer per caller.
   *
   * The whole batch lands or none of it does, so every caller in it gets the
   * same answer — there is no state where some of them were told their event
   * was safe and the transaction then rolled back underneath them.
   */
  private commit(batch: Queued[]): void {
    try {
      this.buffer.enqueueAll(batch.map((q) => q.event));
    } catch (e) {
      for (const q of batch) q.reject(e);
      return;
    }
    // A caller that stopped waiting is not a problem — its event is committed
    // either way.
    for (const q of batch) q.resolve();
  }
}

function sleep(ms: number): Promise<void> {
  // Not `unref`'d: a flush is a wait the caller is explicitly awaiting, and
  // letting Node exit underneath it would leave that promise unresolved.
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function noop(): void {}
