/**
 * The whole path, against a server that checks the signature the way the real
 * one does.
 *
 * Everything else in this suite tests a piece. This tests that the pieces add
 * up: that the bytes signed are the bytes sent, that the headers are the ones
 * `crates/server/src/auth.rs` reads, that a 2xx clears the buffer, and that a
 * `bad_request` costs exactly the event that caused it.
 */

import assert from "node:assert/strict";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { test } from "node:test";

import { Raqeebah } from "../src/client.ts";
import { hmacKey, sign } from "../src/signing.ts";

const API_KEY =
  "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SERVICE_ID = "6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30";

interface Received {
  path: string;
  events: Record<string, any>[];
}

interface Fake {
  url: string;
  received: Received[];
  close: () => Promise<void>;
}

/**
 * `reject` names an event's message that the server refuses with `bad_request`,
 * standing in for one the real server would refuse — an over-long line, a
 * timestamp outside the window.
 */
async function fakeServer(reject?: string): Promise<Fake> {
  const received: Received[] = [];
  const key = hmacKey(API_KEY);

  const server: Server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (c: Buffer) => chunks.push(c));
    req.on("end", () => {
      const body = Buffer.concat(chunks);

      const answer = (status: number, payload: unknown): void => {
        res.writeHead(status, { "content-type": "application/json" });
        res.end(JSON.stringify(payload));
      };

      // Exactly the checks the real server makes, in the order it makes them.
      if (req.headers["x-service-id"] !== SERVICE_ID) {
        return answer(401, { error: "invalid_api_key", message: "unknown service" });
      }
      const timestamp = Number(req.headers["x-timestamp"]);
      if (!Number.isInteger(timestamp)) {
        return answer(401, { error: "stale_timestamp", message: "not an integer" });
      }
      if (Math.abs(Math.floor(Date.now() / 1000) - timestamp) > 60) {
        return answer(401, { error: "stale_timestamp", message: "outside the window" });
      }
      if (req.headers["x-signature"] !== sign(key, timestamp, body)) {
        return answer(401, { error: "bad_signature", message: "does not verify" });
      }

      if (req.url === "/services/whoami") {
        return answer(200, {
          service_id: SERVICE_ID,
          project_id: SERVICE_ID,
          project_name: "billing",
          process_name: "worker",
        });
      }

      if (req.url === "/events/batch") {
        const parsed = JSON.parse(body.toString("utf8")) as {
          events: Record<string, any>[];
        };

        if (reject && parsed.events.some((e) => e.message === reject)) {
          return answer(400, {
            error: "bad_request",
            message: "message exceeds 1048576 bytes",
          });
        }

        received.push({ path: req.url, events: parsed.events });
        return answer(200, {
          results: parsed.events.map((_, i) => ({
            sequence_number: i,
            chain_hash: "0".repeat(64),
            inserted: true,
          })),
          inserted: parsed.events.length,
          duplicates: 0,
        });
      }

      answer(404, { error: "not_found", message: "no such route" });
    });
  });

  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;

  return {
    url: `http://127.0.0.1:${port}`,
    received,
    close: () =>
      new Promise<void>((resolve, reject_) => {
        // `fetch` keeps its connection alive, and `close` alone waits for that
        // to time out — several seconds per test, spent on nothing.
        server.closeAllConnections();
        server.close((e) => (e ? reject_(e) : resolve()));
      }),
  };
}

const connect = (server: string) =>
  Raqeebah.connect({
    server,
    serviceId: SERVICE_ID,
    apiKey: API_KEY,
    // In memory, so a test never writes a database beside the source tree. The
    // delivery path under test is the same either way.
    buffer: { kind: "inMemory" },
  });

test("events reach a server that verifies the signature", async () => {
  const fake = await fakeServer();
  try {
    const raqeebah = await connect(fake.url);

    await raqeebah.log("gathering yesterday's rows");
    await raqeebah.logWith("rows gathered", { rows: 18_204 });

    const run = await raqeebah.run("nightly-report");
    await run.success();

    await raqeebah.shutdown(5_000);

    const events = fake.received.flatMap((r) => r.events);
    assert.equal(events.length, 5, "init, two logs, run init, run success");

    const ambient = events.filter((e) => e.run_id === raqeebah.runId);
    assert.equal(ambient[0]!.status, "init");
    assert.equal(ambient[0]!.metadata.sdk, "node");
    assert.equal(ambient[1]!.message, "gathering yesterday's rows");
    assert.equal(ambient[2]!.metadata.rows, 18_204);

    const runEvents = events.filter((e) => e.run_id === run.id);
    assert.deepEqual(
      runEvents.map((e) => e.status),
      ["init", "success"],
    );
    assert.equal(runEvents[0]!.metadata.name, "nightly-report");

    // Everything acknowledged, so nothing is left waiting.
    assert.equal(raqeebah.bufferForTest().pending(), 0);
  } finally {
    await fake.close();
  }
});

/**
 * A trailing slash on the server URL must not produce `//events/batch`. It is
 * the single most likely thing to be in someone's environment variable.
 */
test("a trailing slash on the server url is harmless", async () => {
  const fake = await fakeServer();
  try {
    const raqeebah = await connect(`${fake.url}/`);
    await raqeebah.log("one");
    await raqeebah.shutdown(5_000);

    assert.ok(fake.received.every((r) => r.path === "/events/batch"));
    assert.equal(raqeebah.bufferForTest().pending(), 0);
  } finally {
    await fake.close();
  }
});

/**
 * The bisection, end to end. One event the server will never accept is isolated
 * and dropped; everything queued behind it is still delivered.
 */
test("one refused event is dropped and the rest still arrive", async () => {
  const fake = await fakeServer("poison");
  try {
    const raqeebah = await connect(fake.url);

    for (let n = 0; n < 8; n++) {
      await raqeebah.log(n === 4 ? "poison" : `event ${n}`);
    }

    await raqeebah.shutdown(5_000);

    const delivered = fake.received.flatMap((r) => r.events);
    const messages = delivered.map((e) => e.message).filter(Boolean);

    assert.ok(!messages.includes("poison"), "the refused event must not be stored");
    for (let n = 0; n < 8; n++) {
      if (n === 4) continue;
      assert.ok(messages.includes(`event ${n}`), `event ${n} must still arrive`);
    }

    assert.equal(raqeebah.bufferForTest().pending(), 0, "the queue is not wedged");
    assert.equal(raqeebah.bufferForTest().droppedEvents(), 1);
  } finally {
    await fake.close();
  }
});

/**
 * A wrong key fails in front of you, at `connect`, rather than surfacing later
 * as a rejected signature on the sender loop where the application never sees
 * it. That is the entire reason the handshake exists.
 */
test("a credential the server refuses fails at connect", async () => {
  const fake = await fakeServer();
  try {
    await assert.rejects(
      () =>
        Raqeebah.connect({
          server: fake.url,
          serviceId: "00000000-0000-4000-8000-000000000000",
          apiKey: API_KEY,
          buffer: { kind: "inMemory" },
        }),
      (e: Error & { kind?: string }) =>
        e.kind === "config" && e.message.includes("invalid_api_key"),
    );
  } finally {
    await fake.close();
  }
});

/**
 * `shutdown(timeout)` has to be a real bound, not an advisory one.
 *
 * Rust can leave a sender thread stuck in a request, because a thread does not
 * stop the process exiting. In Node a pending request and a pending timer both
 * do — so an early version of this hung indefinitely against a server that never
 * answered, which is exactly the situation a bounded shutdown exists for.
 *
 * The bound is twice the timeout, as it is in Rust: `shutdown` waits for the
 * buffer to drain, then waits for the sender to stop, and gives each the full
 * timeout.
 */
test("shutdown is bounded even when the server never answers", async () => {
  const stalled = createServer((req, res) => {
    req.resume();
    if (req.url === "/services/whoami") {
      // Answered without checking the signature: this test is about the
      // timeout, and the handshake only has to get out of the way.
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ service_id: SERVICE_ID, project_id: SERVICE_ID, project_name: "p", process_name: "q" }));
      return;
    }
    // A batch request that is never answered.
  });

  await new Promise<void>((resolve) => stalled.listen(0, "127.0.0.1", resolve));
  const { port } = stalled.address() as AddressInfo;

  try {
    const raqeebah = await connect(`http://127.0.0.1:${port}`);
    await raqeebah.log("this will never be delivered");

    const started = Date.now();
    await assert.rejects(
      () => raqeebah.shutdown(300),
      (e: Error & { kind?: string }) => e.kind === "flush_timeout",
    );
    const elapsed = Date.now() - started;

    // Twice the timeout plus room for a slow machine — and nowhere near the
    // 30-second request timeout it would otherwise have waited out.
    assert.ok(elapsed < 3_000, `shutdown took ${elapsed}ms for a 300ms timeout`);
    assert.ok(raqeebah.bufferForTest().pending() > 0, "the events are kept");
  } finally {
    stalled.closeAllConnections();
    await new Promise<void>((resolve, reject_) =>
      stalled.close((e) => (e ? reject_(e) : resolve())),
    );
  }
});

/** An unreachable server is a transport failure, and it says which one. */
test("an unreachable server fails at connect as transport", async () => {
  await assert.rejects(
    () =>
      Raqeebah.connect({
        // Port 1 is reserved and refuses immediately.
        server: "http://127.0.0.1:1",
        serviceId: SERVICE_ID,
        apiKey: API_KEY,
        buffer: { kind: "inMemory" },
      }),
    (e: Error & { kind?: string }) => e.kind === "transport",
  );
});
