import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { EventBuffer } from "../src/buffer.ts";
import { FINISHED, INIT, LOG, lifecycleEvent, serializeEvent } from "../src/event.ts";

/**
 * A row of a given status and age, written straight to the table.
 *
 * The public surface has no way to backdate an event, and backdating is the
 * whole point of testing the age bound.
 */
function insertAged(
  buffer: EventBuffer,
  status: string,
  ageSeconds: number,
  byteLen: number,
): void {
  buffer
    .connectionForTest()
    .prepare(
      "INSERT INTO outbox (run_id, status, payload, byte_len, created_at) " +
        "VALUES ('r', ?1, '{}', ?2, unixepoch() - ?3)",
    )
    .run(status, byteLen, ageSeconds);
}

const logEvent = (run: string, n: number) =>
  lifecycleEvent("cli", run, n, LOG, {});

test("ack deletes exactly what was delivered", async () => {
  const buffer = await EventBuffer.inMemory();
  buffer.enqueueAll(Array.from({ length: 5 }, (_, n) => logEvent("r", n)));

  const claimed = buffer.claim(3);
  assert.equal(claimed.ids.length, 3);
  buffer.ack(claimed.ids.slice(0, 2));
  assert.equal(buffer.pending(), 3);
});

test("nack returns rows to the queue and counts the attempt", async () => {
  const buffer = await EventBuffer.inMemory();
  buffer.enqueueAll([logEvent("r", 0)]);

  const claimed = buffer.claim(10);
  assert.equal(buffer.claim(10).ids.length, 0, "still claimed");

  buffer.nack(claimed.ids);
  assert.equal(buffer.claim(10).ids.length, 1);
});

/**
 * Two invocations of the same process share one buffer file. If their claims
 * could overlap, both would send the same events and one would delete rows the
 * other was still using.
 */
test("two holders never claim the same row", async () => {
  const buffer = await EventBuffer.inMemory();
  buffer.enqueueAll(Array.from({ length: 4 }, (_, n) => logEvent("r", n)));

  buffer.setTokenForTest("aaaa");
  const first = buffer.claim(2);
  buffer.setTokenForTest("bbbb");
  const second = buffer.claim(10);

  assert.equal(first.ids.length, 2);
  assert.equal(second.ids.length, 2);
  assert.ok(first.ids.every((id) => !second.ids.includes(id)));
});

/** Oldest first, so leftovers from a previous invocation drain ahead of this run's own events. */
test("claiming takes the oldest rows first", async () => {
  const buffer = await EventBuffer.inMemory();
  buffer.enqueueAll(Array.from({ length: 5 }, (_, n) => logEvent("r", n)));

  const claimed = buffer.claim(2);
  const keys = claimed.payloads.map(
    (p) => (JSON.parse(p) as { idempotency_key: string }).idempotency_key,
  );
  assert.deepEqual(keys, ["cli.0", "cli.1"]);
});

/**
 * The payload is what gets resent, byte for byte, on every attempt. If it were
 * re-serialized between attempts the timestamp's formatting could differ, and
 * `UNIQUE (run_id, idempotency_key, timestamp)` would insert a duplicate rather
 * than recognising the retry.
 */
test("claiming returns the payload exactly as stored", async () => {
  const buffer = await EventBuffer.inMemory();
  const event = lifecycleEvent("cli", "run-1", 0, INIT, { pid: 9 });
  const expected = serializeEvent(event);
  buffer.enqueueAll([event]);

  assert.equal(buffer.claim(1).payloads[0], expected);
});

test("the dropped counter accumulates", async () => {
  const buffer = await EventBuffer.inMemory();
  assert.equal(buffer.droppedEvents(), 0);
  buffer.addDropped(3);
  buffer.addDropped(4);
  assert.equal(buffer.droppedEvents(), 7);
});

/**
 * The whole batch lands or none of it does. A partial commit would leave some
 * callers told their event was safe when the transaction rolled back underneath
 * them.
 */
test("enqueueing is one transaction", async () => {
  const buffer = await EventBuffer.inMemory();
  buffer.enqueueAll(Array.from({ length: 300 }, (_, n) => logEvent("r", n)));
  assert.equal(buffer.pending(), 300);

  buffer.enqueueAll([]);
  assert.equal(buffer.pending(), 300, "an empty batch is a no-op");
});

/**
 * One database per service, named exactly as the Rust SDK names it, so the two
 * are interchangeable on disk and a service that switches SDKs still delivers
 * whatever the old one had buffered.
 */
test("a durable buffer is {service_id}.db in the given directory", async () => {
  const dir = mkdtempSync(join(tmpdir(), "raqeebah-test-"));
  const serviceId = "6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30";

  try {
    const buffer = await EventBuffer.open(dir, serviceId);
    buffer.enqueueAll([logEvent("r", 0)]);
    assert.equal(buffer.pending(), 1);
    buffer.close();

    // Reopening finds what the last one left, which is the guarantee the whole
    // design exists for.
    const reopened = await EventBuffer.open(dir, serviceId);
    assert.equal(reopened.pending(), 1);
    assert.equal(
      (JSON.parse(reopened.claim(1).payloads[0]!) as { run_id: string }).run_id,
      "r",
    );
    reopened.close();
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

/**
 * The lease is what makes a crashed process recoverable. Without the sweep its
 * rows stay claimed forever, so events that were buffered successfully are never
 * sent — the loss the durable buffer exists to prevent, reached by another road.
 */
test("the sweep reclaims past the lease and not before", async () => {
  const buffer = await EventBuffer.inMemory();
  try {
    buffer.enqueueAll([logEvent("r", 0)]);
    buffer.claim(10);

    assert.equal(buffer.sweepExpired(), 0, "still within the lease");

    // Age the claim past the lease, as a dead holder's would be.
    buffer
      .connectionForTest()
      .prepare("UPDATE outbox SET claimed_at = unixepoch() - ?1")
      .run(121);

    assert.equal(buffer.sweepExpired(), 1);
    assert.equal(buffer.claim(10).ids.length, 1, "claimable again");
  } finally {
    buffer.close();
  }
});

/** Releasing frees this holder's rows and leaves everyone else's alone. */
test("releaseAll frees only this holder's rows", async () => {
  const buffer = await EventBuffer.inMemory();
  try {
    buffer.enqueueAll(Array.from({ length: 4 }, (_, n) => logEvent("r", n)));

    buffer.setTokenForTest("aaaa");
    buffer.claim(2);
    buffer.setTokenForTest("bbbb");
    buffer.claim(2);

    buffer.releaseAll();

    // Only bbbb's two came back.
    assert.equal(buffer.claim(10).ids.length, 2);
  } finally {
    buffer.close();
  }
});

/**
 * Older than the server's acceptance window, so it could never be delivered — it
 * would sit at the head of the queue being refused as `bad_request`, which is not
 * retryable.
 */
test("events too old to be accepted are evicted", async () => {
  const buffer = await EventBuffer.inMemory();
  try {
    insertAged(buffer, LOG, 8 * 24 * 3600, 10);
    insertAged(buffer, LOG, 60, 10);

    assert.equal(buffer.evict(), 1);
    assert.equal(buffer.pending(), 1);
    assert.equal(buffer.droppedEvents(), 1);
  } finally {
    buffer.close();
  }
});

/**
 * The one rule that makes a bounded buffer survivable: a flood of log lines must
 * not take the events that say a run started and ended.
 */
test("eviction drops log rows and never lifecycle rows", async () => {
  const buffer = await EventBuffer.inMemory();
  try {
    insertAged(buffer, INIT, 60, 10);
    // Past MAX_ROWS (100,000) by enough to force a trim.
    const rows = Array.from({ length: 100_050 }, () => logEvent("r", 0));
    buffer.enqueueAll(rows);
    insertAged(buffer, FINISHED, 60, 10);

    const dropped = buffer.evict();
    assert.ok(dropped >= 50, `expected the overflow to be trimmed, got ${dropped}`);

    const lifecycle = buffer
      .connectionForTest()
      .prepare("SELECT count(*) AS n FROM outbox WHERE status <> 'log'")
      .get();
    assert.equal(lifecycle?.n, 2, "init and finished must survive");
  } finally {
    buffer.close();
  }
});

/** Nothing to do on a healthy buffer, and nothing claimed about it. */
test("eviction of a healthy buffer drops nothing", async () => {
  const buffer = await EventBuffer.inMemory();
  try {
    buffer.enqueueAll([logEvent("r", 0)]);
    assert.equal(buffer.evict(), 0);
    assert.equal(buffer.pending(), 1);
    assert.equal(buffer.droppedEvents(), 0);
  } finally {
    buffer.close();
  }
});
