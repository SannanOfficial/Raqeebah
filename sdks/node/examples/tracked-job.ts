/**
 * Runs: the thing the CLI cannot do.
 *
 * ```text
 * node examples/tracked-job.ts
 * ```
 *
 * A wrapper watching from outside only ever learns an exit code, which is why
 * `raqeebah run` reports `finished` and puts the code in metadata. Called from
 * inside the work, the SDK knows what it was measuring, so it asserts `success`
 * or `failure` outright.
 *
 * Five shapes, in order: a run that succeeds, a run that fails with a reason,
 * `track` over work that returns, `track` over work that throws, and `track`
 * over work that rejects. Then one run deliberately left open.
 */

import { Raqeebah } from "../src/index.ts";
import { config } from "./common.ts";

/** An ordinary application error type. Its `message` is what the failure event carries. */
class IndexFailed extends Error {
  constructor(message: string) {
    super(message);
    this.name = "IndexFailed";
  }
}

const raqeebah = await Raqeebah.connect(config());

await explicitSuccess();
await explicitFailure();
await trackedSuccess();
await trackedFailure();
await trackedThrow();
await leftOpen();

await raqeebah.shutdown(5_000);

/** The long form: start a run, say things about it, end it yourself. */
async function explicitSuccess(): Promise<void> {
  // The name is carried in the init event's metadata. There is no run-name
  // column — a run is identified by its id — but metadata is searchable, so that
  // is where a readable label belongs.
  const run = await raqeebah.run("nightly-report");
  console.log(`run ${run.id} — nightly-report`);

  await run.log("gathering yesterday's rows");
  await run.logWith("rows gathered", { rows: 18_204 });

  await run.success();
}

/** A failure carries a reason, and the reason is searchable. */
async function explicitFailure(): Promise<void> {
  const run = await raqeebah.run("upload-invoices");
  console.log(`run ${run.id} — upload-invoices`);

  await run.log("connecting to the billing API");

  // The reason goes in the event's `message`, not its metadata, so someone
  // searching for the failure finds it with an ordinary message search.
  await run.failureWith("billing API refused the batch", {
    status: 502,
    batch: "2026-08-14",
  });
}

/**
 * The short form. `track` opens the run, awaits the work, and ends the run
 * according to what the work did.
 */
async function trackedSuccess(): Promise<void> {
  // The work's own value comes back untouched — same type, same value. Raqeebah
  // is watching the work, not taking part in it.
  const rows = await raqeebah.track("rebuild-index", () => rebuildIndex(true));
  console.log(`rebuild-index returned ${rows}`);
}

/** A failing job is recorded as a failure and its error is still yours. */
async function trackedFailure(): Promise<void> {
  try {
    const rows = await raqeebah.track("rebuild-index", () => rebuildIndex(false));
    console.log(`unexpectedly rebuilt ${rows} rows`);
  } catch (e) {
    // `IndexFailed`, not some wrapper Raqeebah invented. A recording problem
    // never becomes the caller's problem, and the error stays the caller's own;
    // recording trouble goes to the Reporter instead.
    console.log(`rebuild-index failed as expected: ${(e as Error).message}`);
  }
}

/**
 * `track` takes a function rather than a promise, so work that throws before its
 * first await is recorded too — the case a promise argument cannot see, because
 * the throw would happen before the promise existed.
 */
async function trackedThrow(): Promise<void> {
  try {
    await raqeebah.track("import-ledger", () => {
      const rows: string[] = "".split("\n").filter(Boolean);
      // An empty file where a header row was expected. Throws, which is the point.
      return rows[0]!.toUpperCase();
    });
  } catch (e) {
    console.log(`import-ledger threw; the run is recorded as a failure: ${(e as Error).message}`);
  }
}

/** Not every run has an outcome yet, and that is a real state rather than a missing one. */
async function leftOpen(): Promise<void> {
  const run = await raqeebah.run("long-migration");
  console.log(`run ${run.id} — long-migration, left open`);
  await run.log("started; this one outlives the process");

  // No terminal event. The server's rollup reports it as `open` rather than
  // guessing an outcome — the same reading the ambient run gets, since a process
  // that is still running has neither succeeded nor failed.
}

function rebuildIndex(succeed: boolean): Promise<number> {
  return succeed
    ? Promise.resolve(9_812)
    : Promise.reject(new IndexFailed("the shard was locked by another writer"));
}
