import assert from "node:assert/strict";
import { test } from "node:test";

import {
  INIT,
  LOG,
  MAX_BATCH_BYTES,
  MAX_BATCH_EVENTS,
  MAX_MESSAGE_BYTES,
  batchBody,
  idempotencyKey,
  lifecycleEvent,
  messageEvent,
  pack,
  serializeEvent,
  truncate,
} from "../src/event.ts";

test("packing stops at the count limit", () => {
  assert.equal(
    pack(new Array(500).fill(10), MAX_BATCH_EVENTS, MAX_BATCH_BYTES),
    100,
  );
});

test("packing stops at the byte limit while under the count limit", () => {
  // Ten events of 300 bytes against a 1000-byte ceiling: three fit
  // (300 + 1 + 300 + 1 + 300 = 902), a fourth would not.
  assert.equal(pack(new Array(10).fill(300), 100, 1000), 3);
});

/**
 * The wedge this exists to prevent: an event too big for the ceiling must still
 * be selected, so it reaches the server, gets rejected, and is isolated — rather
 * than sitting at the head of the queue forever.
 */
test("a single oversized event still ships alone", () => {
  assert.equal(pack([5000], 100, 1000), 1);
  // And it does not drag a neighbour along with it.
  assert.equal(pack([5000, 10], 100, 1000), 1);
});

test("packing an empty queue selects nothing", () => {
  assert.equal(pack([], 100, 1000), 0);
});

test("a packed batch body stays within the ceiling", () => {
  const payloads = Array.from(
    { length: 50 },
    (_, i) => `{"n":${String(i).padStart(200, "0")}}`,
  );
  const lens = payloads.map((p) => Buffer.byteLength(p, "utf8"));
  const n = pack(lens, MAX_BATCH_EVENTS, 2000);
  assert.ok(batchBody(payloads.slice(0, n)).length <= 2000 + 12);
});

test("the batch body is the payloads verbatim", () => {
  assert.equal(
    Buffer.from(batchBody(['{"a":1}', '{"b":2}'])).toString("utf8"),
    '{"events":[{"a":1},{"b":2}]}',
  );
  assert.equal(
    Buffer.from(batchBody([])).toString("utf8"),
    '{"events":[]}',
  );
});

test("truncation cuts on a character boundary", () => {
  // "aéé" is 5 bytes: a(1) é(2) é(2). Cutting at 3 must not split the second é.
  const cut = truncate("aéé", 3);
  assert.equal(cut, "aé");
  assert.equal(Buffer.byteLength(cut, "utf8"), 3);
});

/**
 * The case a code-unit cut gets wrong. An emoji is one code point, two UTF-16
 * code units and four UTF-8 bytes; `slice` at a byte offset would leave a lone
 * surrogate, which is not valid text and would not survive `JSON.stringify`
 * unescaped.
 */
test("truncation never splits a surrogate pair", () => {
  const cut = truncate("ab🙂", 4);
  assert.equal(cut, "ab");
  assert.ok(!/[\uD800-\uDFFF]/.test(cut));
});

test("an oversized message is flagged with its original size", () => {
  const huge = "x".repeat(MAX_MESSAGE_BYTES + 100);
  const event = messageEvent("sdk", "run", 0, LOG, huge, {});
  assert.equal(Buffer.byteLength(event.message!, "utf8"), MAX_MESSAGE_BYTES);
  assert.equal(event.metadata.truncated, true);
  assert.equal(event.metadata.original_bytes, MAX_MESSAGE_BYTES + 100);
});

/**
 * Byte length, not `.length`. A message of two-byte characters measures half its
 * real size in code units, so a code-unit check would let a message the server
 * rejects straight through — and `bad_request` is not retryable.
 */
test("the ceiling is measured in bytes, not code units", () => {
  // Just over the ceiling in bytes, comfortably under it in code units.
  const message = "é".repeat(MAX_MESSAGE_BYTES / 2 + 10);
  assert.ok(message.length < MAX_MESSAGE_BYTES);

  const event = messageEvent("sdk", "run", 0, LOG, message, {});
  assert.equal(event.metadata.truncated, true);
  assert.ok(Buffer.byteLength(event.message!, "utf8") <= MAX_MESSAGE_BYTES);
});

/**
 * A message that fits is left alone, and the caller's metadata survives rather
 * than being replaced by the truncation bookkeeping.
 */
test("an ordinary message keeps its metadata and gains no flags", () => {
  const event = messageEvent("sdk", "run", 7, LOG, "hello", { a: 1 });
  assert.equal(event.message, "hello");
  assert.deepEqual(event.metadata, { a: 1 });
  assert.equal(event.idempotency_key, "sdk.7");
  assert.equal(event.status, LOG);
});

/**
 * The caller's metadata object must not be mutated. It may well be a constant
 * the application logs on every line, and stamping `truncated` into it once
 * would mark every later event with it.
 */
test("the caller's metadata object is not mutated", () => {
  const metadata = { a: 1 };
  messageEvent("sdk", "run", 0, LOG, "x".repeat(MAX_MESSAGE_BYTES + 1), metadata);
  assert.deepEqual(metadata, { a: 1 });
});

/**
 * The namespace is what keeps a CLI wrapper and an SDK inside the same process
 * from numbering into each other's key space.
 */
test("idempotency keys are unique within a run and namespaced", () => {
  assert.notEqual(idempotencyKey("cli", 0), idempotencyKey("cli", 1));
  assert.ok(idempotencyKey("cli", 0).startsWith("cli."));
  assert.notEqual(idempotencyKey("cli", 0), idempotencyKey("sdk", 0));
});

/**
 * The wire shape the server parses. `message` is omitted rather than sent as
 * null for lifecycle events; both deserialize to `None`, but omitting keeps
 * lifecycle events small, and there are two per run forever.
 */
test("the serialized event matches the server's request shape", () => {
  const event = lifecycleEvent("cli", "run-1", 0, INIT, { pid: 42 });
  const value = JSON.parse(serializeEvent(event)) as Record<string, unknown>;

  assert.equal(value.idempotency_key, "cli.0");
  assert.equal(value.run_id, "run-1");
  assert.equal(value.status, "init");
  assert.deepEqual(value.metadata, { pid: 42 });
  assert.ok(!("message" in value));
  assert.ok(String(value.timestamp).includes("T"));
});

/**
 * The timestamp must be RFC 3339 with an explicit offset. chrono rejects a bare
 * local time and an epoch number outright, and the rejection is `bad_request` —
 * not retryable, so every event would be dropped one bisection at a time.
 */
test("the timestamp carries an explicit UTC offset", () => {
  const event = lifecycleEvent("sdk", "run-1", 0, INIT, {});
  assert.match(event.timestamp, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/);
});

/** Metadata that is not a JSON object becomes `{}`, as it does in Rust. */
test("non-object metadata becomes an empty object", () => {
  const fromArray = messageEvent("sdk", "r", 0, LOG, "m", [1, 2] as never);
  assert.deepEqual(fromArray.metadata, {});

  const fromNull = lifecycleEvent("sdk", "r", 0, INIT, null as never);
  assert.deepEqual(fromNull.metadata, {});
});
