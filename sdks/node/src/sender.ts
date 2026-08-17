import { randomInt } from "node:crypto";

import type { EventBuffer } from "./buffer.ts";
import { classify, ServerError } from "./error.ts";
import { batchBody, MAX_BATCH_BYTES, MAX_BATCH_EVENTS, pack } from "./event.ts";
import type { Credential, Transport } from "./transport.ts";

const BATCH_PATH = "/events/batch";

const FLUSH_INTERVAL_MS = 100;

/**
 * The shortest gap between attempts while draining. Long enough that a failing
 * server is not hammered, short enough that a ten-second flush still gets tens
 * of chances at a server that is coming back up.
 */
const DRAIN_BACKOFF_MS = 250;

/** How long delivery must go untroubled before recovery is announced. */
const RECOVERY_QUIET_MS = 5_000;

/**
 * How often the buffer is swept and trimmed while the sender is idle.
 *
 * The CLI does this once, at startup, because a `raqeebah run` invocation is
 * short. A sender embedded in a service can run for months, and startup-only
 * maintenance would leave exactly the unbounded growth the bounds exist to stop.
 * A minute is far below the lease and the age ceiling, so nothing is ever
 * reclaimed or dropped late for want of a pass.
 */
const MAINTENANCE_INTERVAL_MS = 60_000;
const BASE_BACKOFF_MS = 500;
const MAX_BACKOFF_MS = 60_000;

/**
 * Which kind of trouble delivery is in. The two read very differently to
 * whoever is watching: one means the server is refusing to keep up, the other
 * means it is not answering at all.
 */
export type Trouble = "throttled" | "unreachable";

/**
 * Where the sender's diagnostics go.
 *
 * The sender learns things nobody asked it about — that the server is
 * unreachable, that a credential was refused, that an event was dropped — and
 * they have to reach a human somehow. A library embedded in someone else's
 * process owns no output of its own, and printing there would be writing over
 * output that is not its to write on. So the destination is the caller's to
 * decide.
 */
export interface Reporter {
  /** The buffer could not be read or written. The sender stops after this. */
  bufferFailed(message: string): void;
  /** One event the server will never accept, dropped so the queue can move. */
  discarded(error: ServerError): void;
  /**
   * Events dropped to keep the buffer inside its age and size bounds.
   *
   * Not a failure — it is the buffer doing what it was built to do — but it
   * costs events, and an event this project drops is never dropped quietly.
   */
  evicted(count: number): void;
  /** Delivery has started failing. Called once per episode, not per attempt. */
  failing(trouble: Trouble, message: string): void;
  /** Delivery is working again, after a quiet period. */
  recovered(): void;
  /** The credential was refused. Nothing further will be sent. */
  fatal(error: ServerError): void;
  /** A flush gave up before the buffer had drained. */
  flushTimeout(timeoutMs: number): void;
}

/**
 * Reports trouble once per episode, not once per attempt.
 *
 * A sender that reports a retry every second during an outage is worse than the
 * outage. Its own class because the rule is easy to state and easy to break by
 * tidying, and because it is the one part of the send loop worth asserting
 * without a socket, a buffer or a server.
 */
export class Episode {
  private readonly reporter: Reporter;
  private readonly quietMs: number;
  private failingNow = false;
  private lastTrouble: number | undefined;

  constructor(reporter: Reporter, quietMs: number = RECOVERY_QUIET_MS) {
    this.reporter = reporter;
    this.quietMs = quietMs;
  }

  failing(trouble: Trouble, message: string): void {
    this.lastTrouble = Date.now();

    if (this.failingNow) return;
    this.failingNow = true;

    this.reporter.failing(trouble, message);
  }

  /**
   * Recovery is only announced after a quiet period, which matters under
   * throttling: a rate-limited sender alternates refusal and success many times
   * a second, and a strictly edge-triggered pair would turn that into exactly
   * the flood this exists to prevent.
   */
  recovered(): void {
    if (!this.failingNow) return;
    if (
      this.lastTrouble !== undefined &&
      Date.now() - this.lastTrouble < this.quietMs
    ) {
      return;
    }
    this.failingNow = false;
    this.lastTrouble = undefined;
    this.reporter.recovered();
  }
}

/** Shared between the sender loop and whoever is producing events. */
interface SenderState {
  /** Set when the caller has asked for a drain. */
  flushing: boolean;
  /** Set when the sender has given up on a credential the server rejected. */
  stopped: boolean;
  /**
   * Set while someone is actually awaiting the drain.
   *
   * This, not `flushing`, is what decides whether the sender's timers hold the
   * process open. A drain nobody is waiting on any more must not keep an
   * application alive — and `flushing` stays true forever once set, so using it
   * meant a timed-out shutdown never let the process exit.
   */
  awaited: boolean;
  /**
   * Set when a shutdown ran out of patience. The loop stops at its next turn,
   * and `abandon` aborts whatever request is in flight, so the timeout the
   * caller passed is a real bound rather than an advisory one.
   */
  giveUp: boolean;
  abandon: AbortController;
}

export class SenderHandle {
  private readonly state: SenderState;
  private readonly reporter: Reporter;
  private done: Promise<void> | undefined;

  constructor(state: SenderState, reporter: Reporter, done: Promise<void>) {
    this.state = state;
    this.reporter = reporter;
    this.done = done;
  }

  /**
   * True once the sender has given up — a credential the server refuses, or a
   * buffer it cannot read. The events are still on disk either way.
   */
  gaveUp(): boolean {
    return this.state.stopped;
  }

  /**
   * Asks the sender to drain and waits for it, up to `timeoutMs`.
   *
   * A bounded wait, deliberately. A cron job must not hang because the
   * monitoring server is down — the events stay in the buffer and the next
   * invocation delivers them.
   */
  async flushAndJoin(timeoutMs: number): Promise<void> {
    this.state.flushing = true;

    const done = this.done;
    if (!done) return;
    this.done = undefined;

    const timedOut = Symbol("timed-out");
    this.state.awaited = true;
    let race: unknown;
    try {
      race = await Promise.race([
        done.then(() => undefined),
        sleep(timeoutMs, true).then(() => timedOut),
      ]);
    } finally {
      this.state.awaited = false;
    }

    if (race === timedOut) {
      // Rust can leave its sender thread running here, because a thread does not
      // stop the process from exiting. A pending request and a pending timer both
      // do, so this has to actually stop: the loop ends at its next turn and the
      // request in flight is aborted.
      this.state.giveUp = true;
      this.state.abandon.abort();
      this.reporter.flushTimeout(timeoutMs);
    }
  }
}

/** Starts the send loop. */
export function spawn(
  buffer: EventBuffer,
  transport: Transport,
  credential: Credential,
  reporter: Reporter,
): SenderHandle {
  const state: SenderState = {
    flushing: false,
    stopped: false,
    awaited: false,
    giveUp: false,
    abandon: new AbortController(),
  };
  const sender = new Sender(buffer, transport, credential, reporter, state);
  return new SenderHandle(state, reporter, sender.run());
}

/** What one attempted batch did, from the bisection's point of view. */
type Attempt =
  | { kind: "delivered" }
  /**
   * The server refused this batch's *content*. Retrying it unchanged would fail
   * identically, so it must be narrowed rather than repeated.
   */
  | { kind: "malformed"; error: ServerError }
  | { kind: "fatal"; error: ServerError }
  /**
   * The rendered error, and what the server's `Retry-After` asked for. The hint
   * is absent for a transport failure, which has no response to read a header
   * from.
   */
  | { kind: "transient"; message: string; retryAfter?: number };

/**
 * Worth trying again, or not.
 *
 * `throttled` separates "the server said slow down" from "the server did not
 * answer". They read very differently to whoever is watching, and they now wait
 * differently too: only a throttle arrives with a `Retry-After`.
 */
class SendError extends Error {
  readonly kind: "fatal" | "transient" | "throttled";
  readonly serverError: ServerError | undefined;
  /**
   * What the server's `Retry-After` asked for, in whole seconds.
   *
   * Only a throttle arrives with one, and honouring it beats guessing — so the
   * two retryable kinds now differ in how long they wait as well as in how they
   * read to whoever is watching.
   */
  readonly retryAfter: number | undefined;

  constructor(
    kind: "fatal" | "transient" | "throttled",
    message: string,
    serverError?: ServerError,
    retryAfter?: number,
  ) {
    super(message);
    this.name = "SendError";
    this.kind = kind;
    this.serverError = serverError;
    this.retryAfter = retryAfter;
  }
}

/**
 * The two effects the bisection needs, named so the algorithm can be tested
 * without a socket, a buffer or a server.
 */
export interface BatchSink {
  attempt(ids: readonly number[], payloads: readonly string[]): Promise<Attempt>;
  discard(id: number, error: ServerError): void;
}

/**
 * Delivers a slice, halving it on a content rejection until the offending event
 * is alone, then dropping just that one.
 *
 * Without this, one over-long line or out-of-window timestamp makes the server
 * reject every batch it lands in, forever, and every event behind it in the
 * queue is stuck. Bounded at about seven extra requests for a batch of a
 * hundred, and only in the pathological case.
 */
export async function bisect(
  sink: BatchSink,
  ids: readonly number[],
  payloads: readonly string[],
): Promise<void> {
  if (ids.length === 0) return;

  const attempt = await sink.attempt(ids, payloads);

  switch (attempt.kind) {
    case "delivered":
      return;

    case "fatal":
      throw new SendError("fatal", attempt.error.message, attempt.error);

    case "transient":
      // The wire code is on the front of the rendered error, which is what tells
      // a throttle from an outage. Deliberately still a string test rather than
      // a second field: a transport failure carries no code at all, so this is
      // the one check that classifies both without a separate path for each.
      throw new SendError(
        attempt.message.startsWith("rate_limited") ? "throttled" : "transient",
        attempt.message,
        undefined,
        attempt.retryAfter,
      );

    case "malformed": {
      if (ids.length === 1) {
        sink.discard(ids[0]!, attempt.error);
        return;
      }
      const mid = Math.floor(ids.length / 2);
      await bisect(sink, ids.slice(0, mid), payloads.slice(0, mid));
      await bisect(sink, ids.slice(mid), payloads.slice(mid));
      return;
    }
  }
}

class Sender implements BatchSink {
  private readonly buffer: EventBuffer;
  private readonly transport: Transport;
  private readonly credential: Credential;
  private readonly reporter: Reporter;
  private readonly episode: Episode;
  private readonly state: SenderState;

  private attemptCount = 0;
  /**
   * `undefined` until the first idle moment, so the first pass runs promptly
   * rather than a minute in.
   */
  private lastMaintenance: number | undefined;

  constructor(
    buffer: EventBuffer,
    transport: Transport,
    credential: Credential,
    reporter: Reporter,
    state: SenderState,
  ) {
    this.buffer = buffer;
    this.transport = transport;
    this.credential = credential;
    this.reporter = reporter;
    this.state = state;
    this.episode = new Episode(reporter);
  }

  async run(): Promise<void> {
    const state = this.state;
    for (;;) {
      if (state.giveUp) return;

      const draining = state.flushing;

      let claimed;
      try {
        claimed = this.buffer.claim(MAX_BATCH_EVENTS);
      } catch (e) {
        this.reporter.bufferFailed(describe(e));
        state.stopped = true;
        return;
      }

      if (claimed.ids.length === 0) {
        if (draining) return;
        // Idle is the moment for maintenance: nothing of ours is in flight for
        // the sweep to take back, and against an empty buffer it is two cheap
        // statements.
        this.maintain();
        await sleep(FLUSH_INTERVAL_MS, state.awaited);
        continue;
      }

      try {
        await this.deliver(claimed.ids, claimed.payloads);
        this.episode.recovered();
        this.attemptCount = 0;
      } catch (e) {
        if (!(e instanceof SendError)) {
          this.reporter.bufferFailed(describe(e));
          state.stopped = true;
          return;
        }

        this.release(claimed.ids);

        if (e.kind === "fatal") {
          this.reporter.fatal(e.serverError ?? new ServerError(0, "", e.message));
          state.stopped = true;
          return;
        }

        this.episode.failing(
          e.kind === "throttled" ? "throttled" : "unreachable",
          e.message,
        );
        await this.backoff(e.retryAfter);
      }
    }
  }

  /**
   * Sends one batch, isolating a malformed event if the server refuses the whole
   * thing because of one of them.
   */
  private async deliver(
    ids: readonly number[],
    payloads: readonly string[],
  ): Promise<void> {
    const take = pack(
      payloads.map((p) => Buffer.byteLength(p, "utf8")),
      MAX_BATCH_EVENTS,
      MAX_BATCH_BYTES,
    );

    // Anything the byte ceiling excluded goes straight back, unattempted.
    if (take < ids.length) this.release(ids.slice(take));

    await bisect(this, ids.slice(0, take), payloads.slice(0, take));
  }

  async attempt(
    ids: readonly number[],
    payloads: readonly string[],
  ): Promise<Attempt> {
    try {
      await this.transport.postSigned(
        BATCH_PATH,
        this.credential,
        batchBody(payloads),
        this.state.abandon.signal,
      );

      // Every event in a 2xx is delivered, including those the server reported
      // as `inserted: false` — that flag means it already had the event, which
      // is success. Reading it as a failure would resend the same batch forever.
      this.quietly(() => this.buffer.ack(ids));
      return { kind: "delivered" };
    } catch (e) {
      if (e instanceof ServerError) {
        switch (classify(e.status, e.code)) {
          case "fatal":
            return { kind: "fatal", error: e };
          case "malformed":
            return { kind: "malformed", error: e };
          case "retry":
            return {
              kind: "transient",
              message: e.message,
              ...(e.retryAfter === undefined ? {} : { retryAfter: e.retryAfter }),
            };
        }
      }
      // A transport failure: no response, so no hint.
      return { kind: "transient", message: describe(e) };
    }
  }

  /**
   * Drops a single event the server will never accept.
   *
   * Loud, and recorded. The running total is kept in the buffer so a reader
   * later sees that lines are missing rather than inferring a quiet gap.
   */
  discard(id: number, error: ServerError): void {
    this.quietly(() => {
      this.buffer.ack([id]);
      this.buffer.addDropped(1);
    });
    this.reporter.discarded(error);
  }

  /**
   * Reclaims rows a dead holder left claimed, and trims the buffer to its age
   * and size bounds.
   *
   * Failures here are swallowed on purpose. This is housekeeping on an idle
   * sender, and a buffer that has genuinely broken will say so through the next
   * `claim`, which is where the sender stops. Turning a failed sweep into that
   * same stop would take a working sender down for a maintenance pass it did not
   * need.
   */
  private maintain(): void {
    const now = Date.now();
    if (
      this.lastMaintenance !== undefined &&
      now - this.lastMaintenance < MAINTENANCE_INTERVAL_MS
    ) {
      return;
    }
    this.lastMaintenance = now;

    let evicted = 0;
    this.quietly(() => {
      this.buffer.sweepExpired();
      evicted = this.buffer.evict();
    });

    if (evicted > 0) this.reporter.evicted(evicted);
  }

  private release(ids: readonly number[]): void {
    this.quietly(() => this.buffer.nack(ids));
  }

  /**
   * Waits before the next attempt.
   *
   * A flush must not sit out a full minute of backoff — the caller's own timeout
   * decides how long to keep trying — but it must still wait. Returning
   * immediately here turns the drain into a spin: against a refused connection,
   * which fails instantly, that burns the whole flush window doing nothing.
   */
  private async backoff(retryAfter?: number): Promise<void> {
    const state = this.state;
    const delay = waitFor(this.attemptCount, retryAfter);

    // Only the guess escalates. When the server has named a time, growing the
    // exponent on top of it would answer a later refusal with a minute's wait
    // after being asked for a second — overriding the thing this reads the
    // header to respect.
    if (retryAfter === undefined) this.attemptCount += 1;

    const deadline = Date.now() + delay;

    for (;;) {
      const now = Date.now();
      if (now >= deadline) return;
      const remaining = deadline - now;

      if (state.flushing && remaining > DRAIN_BACKOFF_MS) {
        await sleep(DRAIN_BACKOFF_MS, state.awaited);
        return;
      }

      await sleep(Math.min(remaining, FLUSH_INTERVAL_MS), state.awaited);
    }
  }

  /**
   * Buffer trouble on the acknowledgement paths is swallowed, as it is in Rust.
   * The alternative is worse: the batch has already been delivered, and turning
   * a failed `DELETE` into a send failure would resend every event in it.
   */
  private quietly(work: () => void): void {
    try {
      work();
    } catch {
      /* reported by the next claim, which is where it stops the sender */
    }
  }
}

/**
 * How long to wait before the next attempt.
 *
 * Without a hint this is the old behaviour: an exponential delay drawn down by
 * full jitter. With one, the server has said precisely when to come back, so
 * that figure is honoured as a floor and the jitter shrinks to a spread on top
 * of it — enough that a fleet given the same answer does not return in lockstep,
 * small enough that it is still the wait that was asked for.
 */
export function waitFor(attempt: number, retryAfter?: number): number {
  return retryAfter === undefined
    ? jitter(delayFor(attempt))
    : retryAfter * 1000 + jitter(BASE_BACKOFF_MS);
}

export function delayFor(attempt: number): number {
  return Math.min(BASE_BACKOFF_MS * 2 ** Math.min(attempt, 31), MAX_BACKOFF_MS);
}

/**
 * Full jitter: a delay drawn uniformly from `[0, delay]`.
 *
 * Not decoration. Many hosts running the same job will all fail against a
 * restarting server at the same instant, and a fixed backoff makes them retry in
 * lockstep — turning a restart into a repeating thundering herd.
 */
export function jitter(delay: number): number {
  if (delay <= 0) return 0;
  return randomInt(0, delay + 1);
}

/**
 * `keepAlive` decides whether this timer holds the process open.
 *
 * Node exits when nothing is pending, and an un-`unref`'d timer counts as
 * pending — so a sender polling every 100ms would stop any application from
 * ever exiting. Rust has the opposite default: its sender is a thread, and a
 * thread does not stop `main` from returning.
 *
 * The exception is a drain. There the wait *is* the work someone is awaiting,
 * and letting Node exit underneath it would resolve `shutdown` never, quietly.
 */
function sleep(ms: number, keepAlive = false): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    if (!keepAlive) timer.unref();
  });
}

function describe(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
