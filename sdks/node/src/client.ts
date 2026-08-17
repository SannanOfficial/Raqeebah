import { EventBuffer } from "./buffer.ts";
import {
  DEFAULT_BUFFERING,
  DefaultReporter,
  type Buffering,
  type Config,
} from "./config.ts";
import { validateKeyShape, validateServiceId } from "./credentials.ts";
import { RaqeebahError, ServerError } from "./error.ts";
import { INIT, LOG, type Metadata } from "./event.ts";
import { Run, RunState } from "./run.ts";
import { spawn, type Reporter, type SenderHandle } from "./sender.ts";
import { hmacKey } from "./signing.ts";
import { Transport, type Credential } from "./transport.ts";
import { VERSION } from "./version.ts";
import { Worker } from "./worker.ts";

const WHOAMI_PATH = "/services/whoami";

/**
 * A connection to a Raqeebah server, for one service.
 *
 * Share one across your application; every method is safe to call concurrently.
 *
 * **Call {@link Raqeebah.flush} or {@link Raqeebah.shutdown} before the process
 * ends.** Node's `exit` event is synchronous and cannot await a drain, so
 * without it, events recorded in the last moments wait for the next start (with
 * durable buffering) or are lost (in memory). What the exit handler does instead
 * is report that events are being abandoned, so the omission is visible rather
 * than silent.
 */
export class Raqeebah {
  private readonly buffer: EventBuffer;
  private readonly worker: Worker;
  private readonly reporter: Reporter;
  private readonly ambient: RunState;
  private sender: SenderHandle | undefined;
  private readonly onExit: () => void;

  private constructor(
    buffer: EventBuffer,
    worker: Worker,
    reporter: Reporter,
    sender: SenderHandle | undefined,
    ambient: RunState,
  ) {
    this.buffer = buffer;
    this.worker = worker;
    this.reporter = reporter;
    this.sender = sender;
    this.ambient = ambient;

    this.onExit = () => this.reportAbandoned();
    process.on("exit", this.onExit);
  }

  /**
   * Opens the buffer, verifies the credentials with the server, and starts the
   * sender.
   *
   * The credential check is a real request — `POST /services/whoami`, which
   * reads one indexed row, writes nothing and is charged no rate-limit budget.
   * It is here because the alternative is that a wrong key looks like success
   * and only surfaces later as `bad_signature` on the sender loop, where the
   * application never sees it.
   */
  static async connect(config: Config): Promise<Raqeebah> {
    validateKeyShape(config.apiKey);
    validateServiceId(config.serviceId);

    const reporter = config.reporter ?? new DefaultReporter();
    const buffering: Buffering = config.buffer ?? DEFAULT_BUFFERING;

    const buffer =
      buffering.kind === "durable"
        ? await EventBuffer.open(buffering.dir, config.serviceId)
        : await EventBuffer.inMemory();

    // The same two calls the CLI makes the moment it opens the buffer, and for
    // the same reasons.
    //
    // The sweep reclaims rows a previous run claimed and died holding. Without
    // it those events are buffered, durable, and never sent again — the one
    // failure the durable buffer exists to prevent, arrived at by a different
    // road. It can cause a re-send, which is safe: the payload goes back byte
    // for byte, timestamp included, so the server recognises the duplicate.
    //
    // The eviction drops rows already too old for the server's 90-day window.
    // They would be refused as `bad_request`, which is not retryable, so each
    // one is a poison pill at the head of the queue until it is gone.
    buffer.sweepExpired();
    const evicted = buffer.evict();
    if (evicted > 0) reporter.evicted(evicted);

    const transport = new Transport(config.server);
    const credential: Credential = {
      serviceId: config.serviceId,
      hmacKey: hmacKey(config.apiKey),
    };

    try {
      // `{}` is the smallest body that parses, and there must be one because
      // the signature covers it.
      await transport.postSigned(
        WHOAMI_PATH,
        credential,
        Buffer.from("{}", "utf8"),
      );
    } catch (e) {
      buffer.close();
      // A server error at `connect` is a credential problem the caller has to
      // fix, not something to retry — the handshake is the only place a server
      // error is raised to the caller at all.
      if (e instanceof ServerError) throw RaqeebahError.config(e.message);
      throw e;
    }

    const worker = new Worker(buffer);
    const sender = spawn(buffer, transport, credential, reporter);
    const ambient = new RunState();

    const raqeebah = new Raqeebah(buffer, worker, reporter, sender, ambient);

    try {
      // The ambient run gets an `init` and no terminal event. A process that is
      // still running has not succeeded or failed, and `open` is the honest
      // reading — see the server's outcome rollup.
      await worker.record(
        ambient.lifecycle(INIT, {
          pid: process.pid,
          sdk: "node",
          version: VERSION,
        }),
      );
    } catch (e) {
      // A buffer that cannot take the first event will not take any, and the
      // sender is already running against it. Without this it would go on
      // claiming and reporting from a client nobody holds — which is only
      // reachable here because `connect` starts the sender before it can know
      // the buffer works.
      await raqeebah.shutdown(0).catch(ignore);
      throw e;
    }

    return raqeebah;
  }

  /**
   * The id of the ambient run — the one bare {@link Raqeebah.log} calls and the
   * logging hooks attach to.
   */
  get runId(): string {
    return this.ambient.runId;
  }

  /**
   * Records a line against the ambient run.
   *
   * Resolves once the event is committed to the buffer, not once it reaches the
   * server. Delivery happens on a background loop and its troubles go to the
   * {@link Reporter}, because a logging call is the wrong place to learn that a
   * monitoring server is down.
   */
  log(message: string): Promise<void> {
    return this.logWith(message, {});
  }

  /** Records a line with structured metadata beside it. */
  logWith(message: string, metadata: Metadata): Promise<void> {
    return this.worker.record(this.ambient.message(LOG, message, metadata));
  }

  /**
   * Records an arbitrary event against the ambient run.
   *
   * The escape hatch: anything the shaped methods do not cover. `status` must be
   * one the server accepts — `init`, `log`, `success`, `failure` or `finished` —
   * and anything else is rejected as `bad_request` and dropped.
   */
  event(
    status: string,
    message: string | null,
    metadata: Metadata,
  ): Promise<void> {
    const event =
      message === null
        ? this.ambient.lifecycle(status, metadata)
        : this.ambient.message(status, message, metadata);
    return this.worker.record(event);
  }

  /**
   * Starts a run and announces it.
   *
   * `name` is carried in the init event's metadata. The server has no run-name
   * column — a run is identified by its id — but metadata is searchable, so this
   * is where a readable label belongs.
   */
  async run(name: string): Promise<Run> {
    const state = new RunState();
    await this.worker.record(state.lifecycle(INIT, { name, sdk: "node" }));
    return new Run(state, this.worker);
  }

  /**
   * Runs work as a tracked run: `init` before, `success` or `failure` after.
   *
   * The work's own value is returned untouched, and anything it throws is
   * rethrown unchanged. Raqeebah is watching the work, not participating in it,
   * so a recording failure never becomes the caller's failure — those problems
   * go to the {@link Reporter}.
   *
   * A function rather than a promise, so a synchronous throw before the first
   * await is recorded too. Rust takes a future and can afford not to: there,
   * building the future cannot fail.
   *
   * Rust distinguishes a returned `Err` from a panic and tags the second
   * `{"panicked": true}`. JavaScript has one failure channel, so both arrive
   * here as a rejection and are recorded the same way. There is no honest way to
   * tell them apart, and inventing one would put a flag on events that had not
   * earned it.
   */
  async track<T>(name: string, work: () => T | Promise<T>): Promise<T> {
    // If the run cannot be started, the work still has to happen. Losing the
    // record is bad; refusing to do the job because of it is worse.
    let run: Run | undefined;
    try {
      run = await this.run(name);
    } catch {
      run = undefined;
    }

    try {
      const value = await work();
      if (run) await run.success().catch(ignore);
      return value;
    } catch (e) {
      if (run) await run.failure(describeThrown(e)).catch(ignore);
      throw e;
    }
  }

  /**
   * Waits for everything recorded so far to reach the server.
   *
   * Repeatable — the sender keeps running afterwards. Bounded by `timeoutMs`,
   * because a process must not hang on its way out because the monitoring server
   * is down; what is still buffered stays buffered.
   */
  flush(timeoutMs: number): Promise<void> {
    return this.worker.flush(timeoutMs);
  }

  /**
   * Flushes, then stops the sender.
   *
   * Calling it twice is harmless; the second call finds nothing left to stop.
   * The buffer is deliberately left open — a `log` after `shutdown` still
   * commits, and goes out on the next start, exactly as it does in Rust.
   */
  async shutdown(timeoutMs: number): Promise<void> {
    let failure: unknown;
    try {
      await this.flush(timeoutMs);
    } catch (e) {
      failure = e;
    }

    const sender = this.sender;
    this.sender = undefined;
    if (sender) await sender.flushAndJoin(timeoutMs);

    // Only once the sender has stopped, so nothing is released out from under a
    // request still in flight. Anything left claimed here is whatever the flush
    // ran out of time for, and leaving it claimed would make the next start wait
    // out the full two-minute lease before it could send events that are free
    // right now.
    try {
      this.buffer.releaseAll();
    } catch {
      // On the way out, with the caller already holding a flush failure to
      // hear about. A lease that expires in two minutes is not worth
      // displacing it.
    }

    if (failure !== undefined) throw failure;
  }

  /**
   * The last word on unsent events.
   *
   * The `exit` event is synchronous, so it cannot flush — awaiting there is not
   * possible, and Node is already past the point of running more I/O. So it does
   * the only useful thing left: says that events are being abandoned, rather
   * than letting them disappear quietly. This is Rust's `Drop`, in the one place
   * Node offers to put it.
   */
  private reportAbandoned(): void {
    process.removeListener("exit", this.onExit);

    if (this.sender === undefined) {
      // Already shut down cleanly.
      this.buffer.close();
      return;
    }

    try {
      const pending = this.buffer.pending();
      if (pending > 0) {
        this.reporter.bufferFailed(
          `dropped with ${pending} event(s) unsent — call flush() or shutdown() before exit`,
        );
      }
    } catch {
      // Nothing useful to say about a buffer that cannot be read on the way out.
    }

    this.buffer.close();
  }

  /** @internal Used by the logging hooks, which record against the ambient run. */
  ambientState(): RunState {
    return this.ambient;
  }

  /** @internal */
  ingestWorker(): Worker {
    return this.worker;
  }

  /**
   * @internal Test-only: a client with an in-memory buffer and no sender.
   *
   * No sender means nothing drains the buffer, so a test can read back exactly
   * what was recorded — which is the thing worth asserting. The ambient `init`
   * is emitted here as `connect` does it, so the shape of a session under test
   * matches the real one. Rust puts this behind `cfg(test)`; TypeScript has no
   * equivalent, so it is marked internal and excluded from the documented API.
   */
  static async forTest(): Promise<Raqeebah> {
    const buffer = await EventBuffer.inMemory();
    const worker = new Worker(buffer);
    const ambient = new RunState();

    const raqeebah = new Raqeebah(
      buffer,
      worker,
      new DefaultReporter(),
      undefined,
      ambient,
    );

    await worker.record(
      ambient.lifecycle(INIT, {
        pid: process.pid,
        sdk: "node",
        version: "test",
      }),
    );

    return raqeebah;
  }

  /** @internal Test-only. */
  bufferForTest(): EventBuffer {
    return this.buffer;
  }
}

/**
 * What Rust's `E: Display` would have produced.
 *
 * `message`, not the stack: the stack is evidence for a debugger, while this
 * string is what someone searching the dashboard for a failure will match on.
 */
function describeThrown(e: unknown): string {
  if (e instanceof Error) return e.message || e.name;
  return String(e);
}

function ignore(): void {}
