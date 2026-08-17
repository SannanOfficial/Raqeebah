/**
 * Send events to Raqeebah from inside your application.
 *
 * The CLI watches a process from outside and can only report what an exit code
 * told it. An SDK is called from within the work, so it knows what it was
 * measuring and can assert `success` or `failure` outright.
 *
 * ```ts
 * import { Raqeebah } from "@raqeebah/sdk";
 *
 * const raqeebah = await Raqeebah.connect({
 *   server: "https://logs.internal:3000",
 *   serviceId,
 *   apiKey,
 *   buffer: { kind: "durable", dir: "/var/lib/myapp/raqeebah" },
 * });
 *
 * await raqeebah.log("starting the nightly report");
 *
 * await raqeebah.track("nightly-report", () => generateReport());
 *
 * // Required. See below.
 * await raqeebah.shutdown(5_000);
 * ```
 *
 * # Flush before you exit
 *
 * {@link Raqeebah.flush} or {@link Raqeebah.shutdown} must be called before the
 * process ends. Node's `exit` event cannot do it: draining is asynchronous, and
 * `exit` handlers are synchronous and run after the loop has stopped. What the
 * exit handler does instead is report that events are being abandoned, so the
 * omission is visible rather than silent.
 *
 * # What the guarantees are
 *
 * `await raqeebah.log(…)` resolves once the event is **committed to the
 * buffer**, which is the same promise the CLI makes: an outage or a crash delays
 * delivery rather than losing it. It does *not* mean the server has it —
 * delivery happens on a background loop, and its troubles are reported to a
 * {@link Reporter} rather than thrown from the call that produced the event. A
 * logging call is the wrong place to discover that a monitoring server is down.
 *
 * That guarantee depends on durable buffering. With `{ kind: "inMemory" }` there
 * is no disk, and unsent events die with the process.
 */

export { Raqeebah } from "./client.ts";
export { Run } from "./run.ts";
export {
  DefaultReporter,
  type Buffering,
  type Config,
} from "./config.ts";
export {
  RaqeebahError,
  ServerError,
  type ErrorKind,
} from "./error.ts";
export type { Metadata } from "./event.ts";
export type { Reporter, Trouble } from "./sender.ts";
