/**
 * The server's error envelope: `{"error": "<code>", "message": "<text>"}`.
 *
 * `code` is kept as a plain string rather than a union type. An unrecognised
 * code from a newer server should classify as retryable and be reported
 * verbatim, not fail to parse.
 */
export class ServerError extends Error {
  readonly status: number;
  readonly code: string;
  /**
   * What the server's `Retry-After` asked for, in whole seconds.
   *
   * Only a `429` carries one, so this is `undefined` everywhere else —
   * including on a transport failure, which has no response to read a header
   * from.
   */
  readonly retryAfter: number | undefined;

  constructor(
    status: number,
    code: string,
    message: string,
    retryAfter?: number,
  ) {
    // `{code} ({status}): {message}` — the same rendering as Rust's `Display`,
    // which the sender relies on to tell a throttle from an outage.
    super(`${code} (${status}): ${message}`);
    this.name = "ServerError";
    this.status = status;
    this.code = code;
    this.retryAfter = retryAfter;
  }
}

/** How the sender should treat a server response. */
export type Disposition =
  /** Try again later. The events stay in the buffer. */
  | "retry"
  /** Stop sending. Retrying cannot help, and the credential needs a human. */
  | "fatal"
  /**
   * The server refused this batch's *content*. Retrying it unchanged would fail
   * identically and block everything behind it, so it gets bisected down to the
   * offending event.
   */
  | "malformed";

/**
 * The three wrong answers this exists to prevent: retrying a bad signature
 * forever, dropping events because the database was briefly down, and letting
 * one malformed event wedge the queue permanently.
 */
export function classify(status: number, code: string): Disposition {
  switch (code) {
    // A credential problem. No amount of waiting fixes a wrong key, and
    // retrying a rejected signature just burns the buffer's lifetime.
    case "invalid_api_key":
    case "bad_signature":
    case "service_revoked":
    case "unauthenticated":
    case "forbidden":
    case "not_found":
      return "fatal";

    // The clock, not the credential. Worth one re-signed attempt — and worth
    // continuing after that, because NTP may well fix it while the events sit
    // in the buffer.
    case "stale_timestamp":
      return "retry";

    // The server meters ingestion per service, so this is an ordinary answer
    // rather than an exotic one: it means "too fast", not "wrong". Retrying is
    // what keeps a throttled sender lossless — and the response carries a
    // `Retry-After` saying exactly how long, which the sender reads from
    // `ServerError.retryAfter` and waits out instead of guessing.
    case "rate_limited":
      return "retry";

    case "bad_request":
      return "malformed";

    default:
      // 5xx, and anything unparseable or unfamiliar. A proxy error page reads
      // like the latter, and those are transient.
      void status;
      return "retry";
  }
}

/**
 * What a call into the SDK can throw.
 *
 * Short on purpose. Delivery problems — an unreachable server, a throttled
 * service, a rejected event — are *not* here: they happen on the sender loop
 * long after the call that produced the event resolved, and they go to the
 * {@link Reporter}. What is here is the narrow set of things that can go wrong
 * at the moment you ask.
 *
 * Rust has one more, `Disconnected`, for a worker thread that died. There is no
 * thread here — the worker is a queue on the event loop — so there is no such
 * failure, and a variant nobody can ever catch would be worse than its absence.
 */
export type ErrorKind =
  /** The credentials or server URL are wrong on their face, or the server refused them at `connect`. */
  | "config"
  /** The event could not be written to the buffer. */
  | "buffer"
  /** `connect` could not reach the server to verify the credentials. */
  | "transport"
  /**
   * A flush ran out of time with events still buffered. They are still on disk
   * (unless buffering is in memory) and go out on the next start.
   */
  | "flush_timeout";

export class RaqeebahError extends Error {
  readonly kind: ErrorKind;
  /** Set only on `flush_timeout`: how many events were still waiting. */
  readonly pending?: number;

  constructor(kind: ErrorKind, message: string, pending?: number) {
    super(message);
    this.name = "RaqeebahError";
    this.kind = kind;
    if (pending !== undefined) this.pending = pending;
  }

  static config(message: string): RaqeebahError {
    return new RaqeebahError("config", message);
  }

  static buffer(message: string): RaqeebahError {
    return new RaqeebahError("buffer", message);
  }

  static transport(message: string): RaqeebahError {
    return new RaqeebahError("transport", message);
  }

  static flushTimeout(pending: number): RaqeebahError {
    return new RaqeebahError(
      "flush_timeout",
      `the flush timed out with ${pending} event(s) still buffered`,
      pending,
    );
  }
}
