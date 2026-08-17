export const INIT = "init";
export const LOG = "log";
export const SUCCESS = "success";
export const FAILURE = "failure";
export const FINISHED = "finished";

/**
 * The server's per-message ceiling (`MAX_MESSAGE_BYTES` in
 * `crates/server/src/routes/events.rs`). A message over it is rejected with
 * `bad_request`, which is not retryable — so an untruncated line would be a
 * permanent poison pill in the buffer rather than a transient failure.
 */
export const MAX_MESSAGE_BYTES = 1024 * 1024;

/**
 * Well under the server's `MAX_BATCH_SIZE` of 1000, so the count limit is never
 * the thing that fails.
 */
export const MAX_BATCH_EVENTS = 100;

/**
 * Half of the server's 2 MiB per-request ingest limit. The margin covers the
 * `{"events":[…]}` envelope and JSON escaping, which can double a message of
 * control characters. Exceeding the server's limit surfaces as `bad_request`
 * rather than a status the client could act on specifically.
 */
export const MAX_BATCH_BYTES = 1024 * 1024;

export type Metadata = Record<string, unknown>;

export interface Event {
  idempotency_key: string;
  run_id: string;
  status: string;
  /** Absent, not null, for lifecycle events — see `serializeEvent`. */
  message?: string;
  metadata: Metadata;
  timestamp: string;
}

/**
 * `UNIQUE (run_id, idempotency_key, timestamp)` is already scoped by run, so a
 * per-run counter is sufficient and costs no entropy call per line — which
 * matters at high line rates.
 *
 * The namespace is the caller's — `cli` for the wrapper, `sdk` for an SDK. It
 * guards against an SDK inheriting a wrapper's `run_id` and numbering its own
 * events from zero: the two would collide on `(run_id, idempotency_key)` and
 * one side's events would be silently swallowed as duplicates. Nothing on the
 * server reads the prefix; it is purely a client-side convention protecting a
 * shared key space.
 */
export function idempotencyKey(namespace: string, sequence: number): string {
  return `${namespace}.${sequence}`;
}

/** A lifecycle event: no message, and metadata the reader will want. */
export function lifecycleEvent(
  namespace: string,
  runId: string,
  sequence: number,
  status: string,
  metadata: Metadata,
): Event {
  return {
    idempotency_key: idempotencyKey(namespace, sequence),
    run_id: runId,
    status,
    metadata: asObject(metadata),
    timestamp: new Date().toISOString(),
  };
}

/**
 * An event carrying text.
 *
 * The message is truncated to the server's ceiling here rather than left to the
 * caller, because an oversized message is not a transient failure — it is
 * `bad_request`, which is not retryable, and it would sit at the head of the
 * queue forever. When that happens the metadata says so, because a truncated
 * message is still evidence but is no longer a faithful copy.
 */
export function messageEvent(
  namespace: string,
  runId: string,
  sequence: number,
  status: string,
  message: string,
  metadata: Metadata,
): Event {
  const fields = { ...asObject(metadata) };

  // Byte length, not `.length`. JavaScript strings are counted in UTF-16 code
  // units, so a message of non-ASCII text measures well under the ceiling by
  // `.length` while being over it on the wire — and the server counts bytes.
  const original = Buffer.byteLength(message, "utf8");
  const truncated = truncate(message, MAX_MESSAGE_BYTES);
  if (Buffer.byteLength(truncated, "utf8") < original) {
    fields.truncated = true;
    fields.original_bytes = original;
  }

  return {
    idempotency_key: idempotencyKey(namespace, sequence),
    run_id: runId,
    status,
    message: truncated,
    metadata: fields,
    timestamp: new Date().toISOString(),
  };
}

/**
 * The wire shape the server parses.
 *
 * `message` is omitted rather than sent as null for lifecycle events; both
 * deserialize to `None`, but omitting keeps lifecycle events small, and there
 * are two per run forever. Field order matches `crates/core/src/event.rs` so
 * the two clients' output can be diffed directly.
 */
export function serializeEvent(event: Event): string {
  const wire: Record<string, unknown> = {
    idempotency_key: event.idempotency_key,
    run_id: event.run_id,
    status: event.status,
  };
  if (event.message !== undefined) wire.message = event.message;
  wire.metadata = event.metadata;
  wire.timestamp = event.timestamp;
  return JSON.stringify(wire);
}

/**
 * Cuts a string to a byte ceiling without splitting a character.
 *
 * Works on the encoded bytes rather than on code units, so a cut never lands
 * inside a multi-byte sequence — including in the middle of a surrogate pair,
 * which a `String.prototype.slice` at a byte offset would happily do.
 */
export function truncate(text: string, maxBytes: number): string {
  const bytes = Buffer.from(text, "utf8");
  if (bytes.length <= maxBytes) return text;

  // Continuation bytes are 0b10xxxxxx. If the byte at the cut is one, the
  // character it belongs to started earlier, so walk back to its lead byte.
  let end = maxBytes;
  while (end > 0 && (bytes[end]! & 0xc0) === 0x80) end--;

  return bytes.toString("utf8", 0, end);
}

/**
 * How many of the leading payloads fit in one batch.
 *
 * Always at least one. A single event larger than the byte ceiling would
 * otherwise never be selected, and the queue would stall on it forever with
 * nothing in the logs to say why — the failure mode this returns `1` to avoid.
 * Oversized events are handled downstream: the server rejects them, and the
 * sender's bisection isolates and drops them with an explanation.
 */
export function pack(
  byteLens: readonly number[],
  maxEvents: number,
  maxBytes: number,
): number {
  let total = 0;
  let count = 0;

  for (const len of byteLens.slice(0, maxEvents)) {
    // +1 for the comma separator between array elements.
    const next = total + len + (count > 0 ? 1 : 0);
    if (count > 0 && next > maxBytes) break;
    total = next;
    count += 1;
  }

  return Math.min(Math.max(count, 1), byteLens.length);
}

/**
 * Builds the batch body from already-serialized payloads.
 *
 * The payloads are concatenated as text, never parsed and re-serialized.
 * `UNIQUE (run_id, idempotency_key, timestamp)` in the events table includes
 * the timestamp, so a retry whose timestamp differs by even its formatting
 * inserts a duplicate instead of being recognised as the same event. Byte
 * identity across attempts is what makes the buffer's crash recovery safe.
 */
export function batchBody(payloads: readonly string[]): Uint8Array {
  return Buffer.from(`{"events":[${payloads.join(",")}]}`, "utf8");
}

/**
 * Metadata that is not a JSON object becomes `{}`, as it does in Rust.
 *
 * The type says `Record<string, unknown>`, but this is a library boundary: the
 * value may have come from untyped JavaScript, and an array reaching the server
 * as `metadata` would be stored and then read back by a dashboard that expects
 * keys.
 */
function asObject(value: unknown): Metadata {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return {};
  }
  return value as Metadata;
}
