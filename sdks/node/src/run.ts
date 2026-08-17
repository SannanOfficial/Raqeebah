import { randomUUID } from "node:crypto";

import {
  FAILURE,
  LOG,
  SUCCESS,
  lifecycleEvent,
  messageEvent,
  type Event,
  type Metadata,
} from "./event.ts";
import type { Worker } from "./worker.ts";

/**
 * This front end's idempotency namespace. See `idempotencyKey` in `event.ts` for
 * why it exists.
 *
 * `sdk`, the same as the Rust SDK, and not a namespace of its own. The
 * namespace guards a key space that two front ends can share inside one process
 * — the CLI adopting an SDK's `run_id`, or the reverse. Two SDKs never share a
 * `run_id`, because each generates its own UUID and the uniqueness constraint is
 * scoped by run. Which SDK produced an event is recorded where it belongs: the
 * `sdk` field of the init event's metadata.
 */
export const NAMESPACE = "sdk";

/** The identity and event numbering of one run. */
export class RunState {
  readonly runId: string;
  private sequence = 0;

  /**
   * A fresh run.
   *
   * The id is a UUID and must stay one: `one_lifecycle_event_per_run` in the
   * schema is keyed on `run_id` alone and is *not* scoped by `service_id`, so
   * two services choosing the same readable name at the same instant would
   * silently see each other's lifecycle events deduplicated away.
   */
  constructor() {
    this.runId = randomUUID();
  }

  private next(): number {
    return this.sequence++;
  }

  lifecycle(status: string, metadata: Metadata): Event {
    return lifecycleEvent(NAMESPACE, this.runId, this.next(), status, metadata);
  }

  message(status: string, message: string, metadata: Metadata): Event {
    return messageEvent(
      NAMESPACE,
      this.runId,
      this.next(),
      status,
      message,
      metadata,
    );
  }
}

/**
 * One execution, from `init` to its terminal event.
 *
 * Letting a `Run` go out of scope without calling {@link Run.success} or
 * {@link Run.failure} leaves it open, and open is a legitimate state — the
 * server's rollup reports such a run as `open` rather than guessing. What it
 * must not do is report a made-up outcome.
 */
export class Run {
  private readonly state: RunState;
  private readonly worker: Worker;
  private finished = false;

  constructor(state: RunState, worker: Worker) {
    this.state = state;
    this.worker = worker;
  }

  /** The run id, as it appears in the dashboard. */
  get id(): string {
    return this.state.runId;
  }

  /** Records a line against this run. */
  log(message: string): Promise<void> {
    return this.logWith(message, {});
  }

  /** Records a line with structured metadata beside it. */
  logWith(message: string, metadata: Metadata): Promise<void> {
    return this.worker.record(this.state.message(LOG, message, metadata));
  }

  /**
   * Ends the run as a success.
   *
   * An SDK may assert this outright, unlike the CLI: it knows what it was
   * measuring, where a wrapper only knows an exit code.
   */
  success(): Promise<void> {
    return this.finish(SUCCESS, null, {});
  }

  /** Ends the run as a failure, with a reason a reader can act on. */
  failure(reason: string): Promise<void> {
    return this.finish(FAILURE, reason, {});
  }

  /** Ends the run as a failure, carrying metadata as well as a reason. */
  failureWith(reason: string, metadata: Metadata): Promise<void> {
    return this.finish(FAILURE, reason, metadata);
  }

  private finish(
    status: string,
    reason: string | null,
    metadata: Metadata,
  ): Promise<void> {
    // Rust's `success`/`failure` consume the run, so ending one twice does not
    // compile. TypeScript has no move semantics, so the same guarantee is a
    // check: a second terminal event would be refused by the server's
    // `one_lifecycle_event_per_run` index anyway, and reporting it as a
    // duplicate rather than sending it keeps the buffer honest.
    if (this.finished) {
      return Promise.resolve();
    }
    this.finished = true;

    const event =
      // The reason goes in `message` rather than metadata so it is reachable by
      // ordinary message search, which is where someone looking for a failure
      // will start.
      reason === null
        ? this.state.lifecycle(status, metadata)
        : this.state.message(status, reason, metadata);

    return this.worker.record(event);
  }
}
