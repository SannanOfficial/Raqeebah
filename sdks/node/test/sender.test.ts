import assert from "node:assert/strict";
import { test } from "node:test";

import { ServerError } from "../src/error.ts";
import {
  Episode,
  bisect,
  delayFor,
  jitter,
  waitFor,
  type BatchSink,
  type Reporter,
  type Trouble,
} from "../src/sender.ts";

const BASE_BACKOFF_MS = 500;
const MAX_BACKOFF_MS = 60_000;

/** Counts what the sender reported, so the once-per-episode rule can be asserted rather than assumed. */
class Recording implements Reporter {
  failingCount = 0;
  recoveredCount = 0;

  bufferFailed(): void {}
  discarded(): void {}
  evicted(): void {}
  failing(_trouble: Trouble, _message: string): void {
    this.failingCount += 1;
  }
  recovered(): void {
    this.recoveredCount += 1;
  }
  fatal(): void {}
  flushTimeout(): void {}
}

/**
 * The server's answer beats the guess.
 *
 * Without a hint the wait is drawn from `[0, delayFor(attempt)]`, which on the
 * first attempt averages a quarter of a second — far less than a server asking
 * for five. Honouring the header is what stops a throttled sender returning
 * before the bucket has refilled.
 */
test("a Retry-After is honoured as a floor", () => {
  for (let i = 0; i < 50; i++) {
    const waited = waitFor(0, 5);
    assert.ok(waited >= 5_000, `waited ${waited}ms, less than the server asked for`);
    // And not much more: it is the server's figure plus a spread, not a figure
    // of our own.
    assert.ok(waited <= 5_000 + BASE_BACKOFF_MS);
  }
});

/**
 * Two hosts told the same thing must not come back in the same instant, which is
 * the whole reason the backoff is jittered at all.
 */
test("a Retry-After still spreads a fleet", () => {
  const first = waitFor(0, 2);
  assert.ok(Array.from({ length: 100 }, () => waitFor(0, 2)).some((d) => d !== first));
});

/** The exponent still governs when the server has said nothing. */
test("without a hint the wait is the old backoff", () => {
  for (let attempt = 0; attempt < 8; attempt++) {
    assert.ok(waitFor(attempt, undefined) <= delayFor(attempt));
  }
});

test("backoff grows and stops growing", () => {
  assert.equal(delayFor(0), BASE_BACKOFF_MS);
  assert.equal(delayFor(1), BASE_BACKOFF_MS * 2);
  assert.equal(delayFor(2), BASE_BACKOFF_MS * 4);

  let previous = 0;
  for (let attempt = 0; attempt < 40; attempt++) {
    const d = delayFor(attempt);
    assert.ok(d >= previous, "backoff must not shrink");
    assert.ok(d <= MAX_BACKOFF_MS, "backoff must stay capped");
    previous = d;
  }
  // A large attempt count must saturate, not overflow to Infinity or wrap to a
  // short delay.
  assert.equal(delayFor(Number.MAX_SAFE_INTEGER), MAX_BACKOFF_MS);
});

test("jitter stays within the delay", () => {
  for (let attempt = 0; attempt < 8; attempt++) {
    const delay = delayFor(attempt);
    for (let i = 0; i < 50; i++) {
      const drawn = jitter(delay);
      assert.ok(drawn >= 0 && drawn <= delay);
    }
  }
  assert.equal(jitter(0), 0);
});

/** Over many draws the jitter must actually spread, or it is not doing the one job it exists for. */
test("jitter is not constant", () => {
  const first = jitter(10_000);
  assert.ok(
    Array.from({ length: 100 }, () => jitter(10_000)).some((d) => d !== first),
  );
});

/**
 * One line when it starts failing, one when it recovers — never one per attempt.
 */
test("trouble is reported once per episode, not once per attempt", () => {
  const recording = new Recording();
  const episode = new Episode(recording, 5_000);

  for (let i = 0; i < 10; i++) {
    episode.failing("unreachable", "connection refused");
  }
  assert.equal(recording.failingCount, 1);

  // Recovery is held back until the trouble has been quiet for a while, which is
  // what stops a throttled sender alternating refusal and success from
  // announcing itself many times a second.
  episode.recovered();
  assert.equal(recording.recoveredCount, 0);

  // A zero-length quiet period stands in for time having passed.
  const impatient = new Episode(recording, 0);
  impatient.failing("throttled", "slow down");
  impatient.recovered();
  assert.equal(recording.recoveredCount, 1);

  // And a second call with nothing having gone wrong says nothing.
  impatient.recovered();
  assert.equal(recording.recoveredCount, 1);
});

/** A server that rejects any batch containing `poison`, exactly as the real one does. */
class FakeServer implements BatchSink {
  delivered: number[] = [];
  discarded: number[] = [];
  requests = 0;

  // A plain field, not a parameter property: `--experimental-strip-types` erases
  // types rather than compiling them, and a parameter property would need code
  // generated for it.
  private readonly poison: number[];

  constructor(poison: number[]) {
    this.poison = poison;
  }

  attempt(ids: readonly number[]) {
    this.requests += 1;
    if (ids.some((id) => this.poison.includes(id))) {
      return Promise.resolve({
        kind: "malformed" as const,
        error: new ServerError(400, "bad_request", "message exceeds 1048576 bytes"),
      });
    }
    this.delivered.push(...ids);
    return Promise.resolve({ kind: "delivered" as const });
  }

  discard(id: number): void {
    this.discarded.push(id);
  }
}

const payloads = (n: number): string[] =>
  Array.from({ length: n }, (_, i) => `{"n":${i}}`);

/**
 * The whole point: one unacceptable event costs exactly itself, and every other
 * event in the batch is still delivered.
 */
test("bisection drops only the offending event", async () => {
  const ids = Array.from({ length: 16 }, (_, i) => i);
  const sink = new FakeServer([7]);

  await bisect(sink, ids, payloads(16));

  assert.deepEqual(sink.discarded, [7]);
  assert.deepEqual(
    [...sink.delivered].sort((a, b) => a - b),
    ids.filter((id) => id !== 7),
  );
});

test("bisection handles several offenders and a wholly bad batch", async () => {
  const sink = new FakeServer([0, 5, 6]);
  await bisect(sink, [0, 1, 2, 3, 4, 5, 6, 7], payloads(8));
  assert.deepEqual([...sink.discarded].sort((a, b) => a - b), [0, 5, 6]);

  const allBad = new FakeServer([0, 1, 2, 3]);
  await bisect(allBad, [0, 1, 2, 3], payloads(4));
  assert.equal(allBad.discarded.length, 4);
  assert.equal(allBad.delivered.length, 0);
});

/**
 * The cost has to stay logarithmic. A linear retry per event would turn a
 * hundred-event batch into a hundred requests every time one is bad.
 */
test("bisection costs about log2 extra requests", async () => {
  const sink = new FakeServer([100]);
  await bisect(sink, Array.from({ length: 128 }, (_, i) => i), payloads(128));
  assert.ok(sink.requests <= 20, `${sink.requests} requests for one bad event in 128`);
});

/** A clean batch must not be split at all — the bisection is a recovery path, not part of the ordinary send. */
test("a clean batch costs one request", async () => {
  const sink = new FakeServer([]);
  await bisect(sink, Array.from({ length: 64 }, (_, i) => i), payloads(64));
  assert.equal(sink.requests, 1);
  assert.equal(sink.delivered.length, 64);
});

/**
 * A credential failure must abort immediately rather than bisecting: the events
 * are fine, and halving the batch would just repeat the rejection on smaller and
 * smaller slices.
 */
test("a fatal response stops without discarding anything", async () => {
  const revoked: BatchSink = {
    attempt: () =>
      Promise.resolve({
        kind: "fatal" as const,
        error: new ServerError(403, "service_revoked", "service is revoked"),
      }),
    discard: () => assert.fail("a revoked credential must not cost any events"),
  };

  await assert.rejects(
    () => bisect(revoked, [1, 2, 3], payloads(3)),
    (e: Error) => e.name === "SendError" && e.message.startsWith("service_revoked"),
  );
});

/**
 * A throttle and an outage both retry, but they read very differently to whoever
 * is watching — so the bisection has to keep them apart on the way out.
 */
test("a throttle is distinguished from an outage", async () => {
  const throttled: BatchSink = {
    attempt: () =>
      Promise.resolve({
        kind: "transient" as const,
        message: "rate_limited (429): slow down",
      }),
    discard: () => assert.fail("a throttle must not cost any events"),
  };

  await assert.rejects(
    () => bisect(throttled, [1], payloads(1)),
    (e: Error) => (e as Error & { kind: string }).kind === "throttled",
  );

  const unreachable: BatchSink = {
    attempt: () =>
      Promise.resolve({ kind: "transient" as const, message: "fetch failed: ECONNREFUSED" }),
    discard: () => assert.fail("an outage must not cost any events"),
  };

  await assert.rejects(
    () => bisect(unreachable, [1], payloads(1)),
    (e: Error) => (e as Error & { kind: string }).kind === "transient",
  );
});
