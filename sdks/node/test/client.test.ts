import assert from "node:assert/strict";
import { test } from "node:test";

import { Raqeebah } from "../src/client.ts";
import { RaqeebahError } from "../src/error.ts";
import { MAX_MESSAGE_BYTES } from "../src/event.ts";

// Each `forTest` client registers an exit handler, as a real one does. Node warns
// at eleven listeners on the same event, and there are more tests than that here.
process.setMaxListeners(0);

interface Recorded {
  idempotency_key: string;
  run_id: string;
  status: string;
  message?: string;
  metadata: Record<string, unknown>;
}

/** Everything recorded so far, in order. */
function recorded(raqeebah: Raqeebah): Recorded[] {
  return raqeebah
    .bufferForTest()
    .claim(10_000)
    .payloads.map((p) => JSON.parse(p) as Recorded);
}

/**
 * The ambient run is announced once and never ended.
 *
 * A process that is still running has not succeeded or failed, and the server
 * reports a run with no terminal event as `open`. Emitting `success` at shutdown
 * would be asserting an outcome nobody measured.
 */
test("connecting announces the ambient run and never ends it", async () => {
  const raqeebah = await Raqeebah.forTest();
  await raqeebah.log("one");

  const events = recorded(raqeebah);
  assert.equal(events.length, 2);
  assert.equal(events[0]!.status, "init");
  assert.equal(events[0]!.run_id, raqeebah.runId);
  assert.equal(events[0]!.metadata.sdk, "node");
  assert.equal(events[1]!.status, "log");
  assert.equal(events[1]!.run_id, raqeebah.runId);

  assert.ok(
    !events.some((e) => ["success", "failure", "finished"].includes(e.status)),
    "the ambient run must be left open",
  );
});

/** The namespace that keeps SDK keys out of the CLI's key space. */
test("events are numbered in the sdk namespace", async () => {
  const raqeebah = await Raqeebah.forTest();
  await raqeebah.log("a");
  await raqeebah.log("b");

  assert.deepEqual(
    recorded(raqeebah).map((e) => e.idempotency_key),
    ["sdk.0", "sdk.1", "sdk.2"],
  );
});

test("a run is announced with its name and ends as a success", async () => {
  const raqeebah = await Raqeebah.forTest();

  const run = await raqeebah.run("nightly-report");
  const runId = run.id;
  await run.log("fetching rows");
  await run.success();

  const mine = recorded(raqeebah).filter((e) => e.run_id === runId);

  assert.equal(mine.length, 3);
  assert.equal(mine[0]!.status, "init");
  assert.equal(mine[0]!.metadata.name, "nightly-report");
  assert.equal(mine[1]!.status, "log");
  assert.equal(mine[2]!.status, "success");

  // A run numbers from zero independently of the ambient run, which is safe
  // because the run id is a fresh UUID.
  assert.equal(mine[0]!.idempotency_key, "sdk.0");
  assert.equal(mine[2]!.idempotency_key, "sdk.2");
  assert.notEqual(runId, raqeebah.runId);
});

/**
 * Rust's `success` and `failure` consume the run, so a second terminal event
 * does not compile. TypeScript cannot express that, so the run refuses instead —
 * the server's `one_lifecycle_event_per_run` index would reject it anyway, and
 * buffering an event that can never be accepted is a bisection nobody needs.
 */
test("a run cannot be ended twice", async () => {
  const raqeebah = await Raqeebah.forTest();

  const run = await raqeebah.run("job");
  await run.success();
  await run.failure("second thoughts");

  const mine = recorded(raqeebah).filter((e) => e.run_id === run.id);
  assert.equal(mine.filter((e) => e.status !== "init").length, 1);
  assert.equal(mine[1]!.status, "success");
});

/** `track` must return the caller's value untouched — it is watching the work, not participating in it. */
test("track records success and returns the caller's value", async () => {
  const raqeebah = await Raqeebah.forTest();

  const value = await raqeebah.track("job", () => 42);
  assert.equal(value, 42);

  const events = recorded(raqeebah);
  assert.equal(events.at(-1)!.status, "success");
});

test("track records failure and rethrows the caller's error", async () => {
  const raqeebah = await Raqeebah.forTest();

  const thrown = new Error("gateway timeout");
  await assert.rejects(
    () =>
      raqeebah.track("job", () => {
        throw thrown;
      }),
    // The caller's own error object, not a wrapper Raqeebah invented.
    (e: unknown) => e === thrown,
  );

  const terminal = recorded(raqeebah).at(-1)!;
  assert.equal(terminal.status, "failure");
  // The reason goes in `message`, so ordinary message search finds it.
  assert.equal(terminal.message, "gateway timeout");
});

/**
 * A rejected promise and a synchronous throw are the same failure to a caller,
 * so they must be the same failure here. Rust takes a future and cannot see the
 * second case at all; taking a function is what closes that gap.
 */
test("track records an asynchronous rejection the same way", async () => {
  const raqeebah = await Raqeebah.forTest();

  await assert.rejects(() =>
    raqeebah.track("job", async () => {
      await Promise.resolve();
      throw new Error("the shard was locked");
    }),
  );

  const terminal = recorded(raqeebah).at(-1)!;
  assert.equal(terminal.status, "failure");
  assert.equal(terminal.message, "the shard was locked");
});

/** A thrown non-Error still has to produce a readable reason rather than "[object Object]". */
test("track describes a thrown non-error", async () => {
  const raqeebah = await Raqeebah.forTest();

  await assert.rejects(() =>
    raqeebah.track("job", () => {
      throw "the wheels came off";
    }),
  );

  assert.equal(recorded(raqeebah).at(-1)!.message, "the wheels came off");
});

/**
 * The promise `log()` makes. If it resolved before the commit, a crash in the
 * next instant would lose an event the caller was told was safe — which is the
 * failure the durable buffer exists to prevent.
 */
test("log resolves only once the event is committed", async () => {
  const raqeebah = await Raqeebah.forTest();
  await raqeebah.log("committed?");

  // No sleep, no polling: if the await resolved, the row is there.
  assert.equal(
    raqeebah.bufferForTest().pending(),
    2,
    "init and the log line must both be committed",
  );
});

/** A burst costs one transaction, and every caller in it is answered. */
test("a burst of logs is committed together", async () => {
  const raqeebah = await Raqeebah.forTest();

  await Promise.all(
    Array.from({ length: 500 }, (_, n) => raqeebah.log(`event ${n}`)),
  );

  assert.equal(raqeebah.bufferForTest().pending(), 501);
});

test("flushing an empty buffer returns at once", async () => {
  const raqeebah = await Raqeebah.forTest();
  const buffer = raqeebah.bufferForTest();
  buffer.ack(buffer.claim(10_000).ids);

  await raqeebah.flush(5_000);
});

/**
 * With no sender draining it, a flush cannot succeed — and must give up on time
 * rather than hang, saying how much is still waiting.
 */
test("a flush that cannot drain times out and says what is left", async () => {
  const raqeebah = await Raqeebah.forTest();
  await raqeebah.log("stuck");

  await assert.rejects(
    () => raqeebah.flush(100),
    (e: unknown) =>
      e instanceof RaqeebahError && e.kind === "flush_timeout" && e.pending === 2,
  );
});

/**
 * A flush must observe every event produced before it, including ones whose
 * commit had not been scheduled yet — otherwise `shutdown` could return having
 * drained a buffer that was still missing the last few lines.
 */
test("a flush waits for events queued before it", async () => {
  const raqeebah = await Raqeebah.forTest();

  // Deliberately not awaited: the commit is still only scheduled.
  void raqeebah.log("queued but not yet committed");

  await assert.rejects(
    () => raqeebah.flush(0),
    (e: unknown) =>
      e instanceof RaqeebahError && e.kind === "flush_timeout" && e.pending === 2,
  );
});

/**
 * An event too large for the server is truncated before it is buffered, not
 * after it is rejected — `bad_request` is not retryable, so an untruncated
 * message would sit at the head of the queue forever.
 */
test("an oversized message is truncated before it is buffered", async () => {
  const raqeebah = await Raqeebah.forTest();
  await raqeebah.log("x".repeat(MAX_MESSAGE_BYTES + 50));

  const logged = recorded(raqeebah).at(-1)!;
  assert.equal(Buffer.byteLength(logged.message!, "utf8"), MAX_MESSAGE_BYTES);
  assert.equal(logged.metadata.truncated, true);
});

/** The escape hatch, for anything the shaped methods do not cover. */
test("event records an arbitrary status with or without a message", async () => {
  const raqeebah = await Raqeebah.forTest();

  await raqeebah.event("finished", null, { exit_code: 0 });
  await raqeebah.event("failure", "the disk filled", { free_bytes: 0 });

  const events = recorded(raqeebah);
  assert.equal(events[1]!.status, "finished");
  assert.ok(!("message" in events[1]!));
  assert.equal(events[1]!.metadata.exit_code, 0);
  assert.equal(events[2]!.status, "failure");
  assert.equal(events[2]!.message, "the disk filled");
});
