import assert from "node:assert/strict";
import { test } from "node:test";

import pino from "pino";
import winston from "winston";

import { Raqeebah } from "../src/client.ts";
import { pinoStream } from "../src/hooks/pino.ts";
import { RaqeebahTransport } from "../src/hooks/winston.ts";

process.setMaxListeners(0);

interface Recorded {
  run_id: string;
  status: string;
  message?: string;
  metadata: Record<string, unknown>;
}

/**
 * Hooks record without waiting for the commit, so a test has to let the loop
 * turn before reading the buffer. Two turns, because the commit is scheduled on
 * the turn after the record.
 */
async function settled(raqeebah: Raqeebah): Promise<Recorded[]> {
  await new Promise((resolve) => setImmediate(resolve));
  await new Promise((resolve) => setImmediate(resolve));
  return raqeebah
    .bufferForTest()
    .claim(10_000)
    .payloads.map((p) => JSON.parse(p) as Recorded);
}

test("the pino stream records msg as the message and the rest as metadata", async () => {
  const raqeebah = await Raqeebah.forTest();
  const logger = pino({ level: "info" }, pinoStream(raqeebah));

  logger.info({ rows: 18_204, source: "ledger" }, "gathered yesterday's rows");
  logger.warn({ retries: 3 }, "the billing API is slow");
  logger.debug("below the level, and never arrives");

  const events = await settled(raqeebah);
  const captured = events.filter((e) => e.status === "log");

  assert.equal(captured.length, 2);
  assert.equal(captured[0]!.message, "gathered yesterday's rows");
  assert.equal(captured[0]!.metadata.rows, 18_204);
  assert.equal(captured[0]!.metadata.source, "ledger");
  // pino's numeric level becomes the label someone reading the dashboard is
  // actually looking for.
  assert.equal(captured[0]!.metadata.level, "info");
  assert.equal(captured[1]!.metadata.level, "warn");
  // `msg` moves to the message and does not also linger in metadata.
  assert.ok(!("msg" in captured[0]!.metadata));
});

/** Records attach to the ambient run, because a logger is built once for the process. */
test("pino records land on the ambient run", async () => {
  const raqeebah = await Raqeebah.forTest();
  pino({ level: "info" }, pinoStream(raqeebah)).info("one");

  const events = await settled(raqeebah);
  assert.ok(events.every((e) => e.run_id === raqeebah.runId));
});

/**
 * A record with no message is stored as its rendered fields rather than as an
 * empty line — and the rendering has to agree with the metadata beside it.
 */
test("a pino record with no message is stored as its fields", async () => {
  const raqeebah = await Raqeebah.forTest();
  pino({ level: "info" }, pinoStream(raqeebah)).info({ batches: 1 });

  const logged = (await settled(raqeebah)).at(-1)!;
  const rendered = JSON.parse(logged.message!) as Record<string, unknown>;
  assert.deepEqual(rendered, logged.metadata);
  assert.equal(rendered.level, "info");
  assert.equal(rendered.batches, 1);
});

/**
 * A stream is entitled to deliver a line in any chunking it likes. Splitting one
 * across two writes must produce one event, not two broken ones.
 */
test("a line split across writes is recorded once", async () => {
  const raqeebah = await Raqeebah.forTest();
  const stream = pinoStream(raqeebah);

  stream.write('{"level":30,"msg":"split ');
  stream.write('across writes"}\n');

  const captured = (await settled(raqeebah)).filter((e) => e.status === "log");
  assert.equal(captured.length, 1);
  assert.equal(captured[0]!.message, "split across writes");
});

/**
 * Something pointed at this destination on purpose wrote a line that is not
 * JSON. Storing it beats dropping it: a silent gap in the register is the one
 * outcome an audit tool must not produce.
 */
test("a line that is not json is kept as the message", async () => {
  const raqeebah = await Raqeebah.forTest();
  const stream = pinoStream(raqeebah);

  stream.write("not json at all\n");

  const logged = (await settled(raqeebah)).at(-1)!;
  assert.equal(logged.message, "not json at all");
});

test("the winston transport records the message and the rest as metadata", async () => {
  const raqeebah = await Raqeebah.forTest();
  const logger = winston.createLogger({
    level: "info",
    transports: [new RaqeebahTransport(raqeebah, { level: "info" })],
  });

  logger.info("gathered yesterday's rows", { rows: 18_204 });
  logger.warn("the billing API is slow", { retries: 3 });
  logger.debug("below the level, and never arrives");

  const captured = (await settled(raqeebah)).filter((e) => e.status === "log");

  assert.equal(captured.length, 2);
  assert.equal(captured[0]!.message, "gathered yesterday's rows");
  assert.equal(captured[0]!.metadata.rows, 18_204);
  assert.equal(captured[0]!.metadata.level, "info");
  assert.equal(captured[1]!.metadata.retries, 3);
  assert.equal(captured[1]!.metadata.level, "warn");
  assert.ok(!("message" in captured[0]!.metadata));
});

/**
 * Winston pipes into its transports and waits for `logged`. A transport that
 * never emits it stalls the logger, which would be a monitoring library
 * blocking the application it monitors.
 */
test("the winston transport emits logged", async () => {
  const raqeebah = await Raqeebah.forTest();
  const transport = new RaqeebahTransport(raqeebah);

  const seen = new Promise<void>((resolve) => transport.once("logged", () => resolve()));

  winston
    .createLogger({ level: "info", transports: [transport] })
    .info("does this come back");

  await seen;
});
