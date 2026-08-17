import { randomBytes } from "node:crypto";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

import { RaqeebahError } from "./error.ts";
import { LOG, serializeEvent, type Event } from "./event.ts";

/**
 * Named `EventBuffer` rather than `Buffer`, which is Rust's name for it.
 * `Buffer` is a Node global, and a class that shadowed it here would make
 * `Buffer.byteLength` inside this module silently mean something else.
 */
export interface Claimed {
  ids: number[];
  payloads: string[];
}

const SCHEMA = `
CREATE TABLE IF NOT EXISTS outbox (
    id          INTEGER PRIMARY KEY,
    run_id      TEXT    NOT NULL,
    status      TEXT    NOT NULL,
    payload     TEXT    NOT NULL,
    byte_len    INTEGER NOT NULL,
    claimed_by  TEXT,
    claimed_at  INTEGER,
    attempts    INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS outbox_available ON outbox (id) WHERE claimed_by IS NULL;

CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
`;

const DROPPED_EVENTS = "dropped_events";

/**
 * How long a claim is honoured before another process may take the rows back.
 *
 * Comfortably above the sender's 30-second per-attempt timeout, so a slow
 * request is never mistaken for a dead process.
 */
const LEASE_SECONDS = 120;

/**
 * The server rejects timestamps more than 90 days old with `bad_request`, and
 * `bad_request` is not retryable — such a row would sit at the head of the queue
 * forever. Seven days keeps a wide margin and bounds how stale a delivered event
 * can be.
 */
const MAX_AGE_SECONDS = 7 * 24 * 3600;

const MAX_ROWS = 100_000;
const MAX_BYTES = 256 * 1024 * 1024;

/** Minimal structural types for the parts of `node:sqlite` used here. */
interface Statement {
  run(...params: unknown[]): { changes: number; lastInsertRowid: number };
  all(...params: unknown[]): Record<string, unknown>[];
  get(...params: unknown[]): Record<string, unknown> | undefined;
}
interface Database {
  exec(sql: string): void;
  prepare(sql: string): Statement;
  close(): void;
}
type DatabaseCtor = new (path: string) => Database;

let cachedCtor: DatabaseCtor | undefined;

/**
 * Loads `node:sqlite`, lazily and once.
 *
 * Lazily, so importing this package on a Node that does not have the builtin
 * still works — nothing fails until you actually ask for a buffer. And with a
 * message that names the requirement, because the raw failure is
 * `ERR_UNKNOWN_BUILTIN_MODULE`, which does not tell anyone what to do about it.
 */
async function sqlite(): Promise<DatabaseCtor> {
  if (cachedCtor) return cachedCtor;
  try {
    const mod = (await import("node:sqlite")) as { DatabaseSync: DatabaseCtor };
    cachedCtor = mod.DatabaseSync;
    return cachedCtor;
  } catch {
    throw RaqeebahError.config(
      `this Node (${process.version}) has no 'node:sqlite'. Raqeebah's durable buffer needs ` +
        "Node 22.5 or later, and 22.5 to 23.3 need the --experimental-sqlite flag.",
    );
  }
}

export class EventBuffer {
  private readonly db: Database;

  /**
   * Random per process, not the pid. Pids are reused, and a reused pid would
   * let a fresh process delete rows a dead one had claimed — silently dropping
   * events that were never sent.
   */
  private token = randomBytes(16).toString("hex");

  private constructor(db: Database) {
    this.db = db;
  }

  /**
   * Opens the buffer for one service.
   *
   * One database per service: batches are per-service anyway (the
   * `x-service-id` header identifies exactly one), so a shared file would need
   * service partitioning in every query and would serialise unrelated senders
   * against each other. The file is `{service_id}.db`, the same name and layout
   * the Rust SDK writes, so the two are interchangeable on disk.
   */
  static async open(dir: string, serviceId: string): Promise<EventBuffer> {
    const Database = await sqlite();

    try {
      mkdirSync(dir, { recursive: true });
    } catch (e) {
      throw RaqeebahError.buffer(
        `could not create the buffer directory ${dir}: ${describe(e)}`,
      );
    }

    const path = join(dir, `${serviceId}.db`);
    let db: Database;
    try {
      db = new Database(path);
      db.exec("PRAGMA journal_mode = WAL");
      db.exec("PRAGMA synchronous = NORMAL");
      db.exec("PRAGMA busy_timeout = 5000");
      db.exec(SCHEMA);
    } catch (e) {
      throw RaqeebahError.buffer(`could not prepare ${path}: ${describe(e)}`);
    }

    return new EventBuffer(db);
  }

  /**
   * A buffer with no file behind it.
   *
   * Here because an application embedding the SDK may not be allowed to write
   * beside itself. The cost is the whole point of the durable buffer: unsent
   * events die with the process. That has to be a choice someone makes, never a
   * default they stumble into.
   */
  static async inMemory(): Promise<EventBuffer> {
    const Database = await sqlite();
    const db = new Database(":memory:");
    db.exec(SCHEMA);
    return new EventBuffer(db);
  }

  /**
   * Persists several events in one transaction.
   *
   * A caller is told its event is safe only once the row is committed. One
   * transaction per event would make that promise cost an fsync each; one per
   * drained batch amortises it, and the whole batch either lands or does not —
   * which is what lets the failure be reported to every waiting caller at once
   * rather than to some of them.
   *
   * Serialized exactly once, here. Every later attempt resends these bytes
   * unchanged — see `batchBody`.
   */
  enqueueAll(events: readonly Event[]): void {
    if (events.length === 0) return;

    try {
      const insert = this.db.prepare(
        "INSERT INTO outbox (run_id, status, payload, byte_len, created_at) " +
          "VALUES (?1, ?2, ?3, ?4, unixepoch())",
      );

      this.db.exec("BEGIN IMMEDIATE");
      try {
        for (const event of events) {
          const payload = serializeEvent(event);
          insert.run(
            event.run_id,
            event.status,
            payload,
            Buffer.byteLength(payload, "utf8"),
          );
        }
        this.db.exec("COMMIT");
      } catch (e) {
        // Without this the connection stays inside a failed transaction and
        // every later write fails too, turning one bad row into a dead buffer.
        try {
          this.db.exec("ROLLBACK");
        } catch {
          /* the transaction was already gone */
        }
        throw e;
      }
    } catch (e) {
      throw RaqeebahError.buffer(`could not buffer events: ${describe(e)}`);
    }
  }

  /**
   * Takes up to `limit` available rows, oldest first.
   *
   * Oldest-first is what makes leftovers from a previous invocation drain ahead
   * of this run's own events without a separate code path.
   *
   * The subquery form is required: `UPDATE … ORDER BY … LIMIT` needs
   * `SQLITE_ENABLE_UPDATE_DELETE_LIMIT`, which is not compiled into the
   * amalgamation Node bundles.
   */
  claim(limit: number): Claimed {
    try {
      const rows = this.db
        .prepare(
          "UPDATE outbox SET claimed_by = ?1, claimed_at = unixepoch() " +
            "  WHERE id IN (SELECT id FROM outbox WHERE claimed_by IS NULL " +
            "                ORDER BY id LIMIT ?2) " +
            "RETURNING id, payload",
        )
        .all(this.token, limit);

      return {
        ids: rows.map((row) => row.id as number),
        payloads: rows.map((row) => row.payload as string),
      };
    } catch (e) {
      throw RaqeebahError.buffer(`could not claim events: ${describe(e)}`);
    }
  }

  /**
   * Deletes delivered rows. Only ever called on a 2xx.
   *
   * Note that `inserted: false` in a batch result is success — it means the
   * server already had that event. Treating it as a failure would resend
   * forever.
   */
  ack(ids: readonly number[]): void {
    if (ids.length === 0) return;
    try {
      const stmt = this.db.prepare("DELETE FROM outbox WHERE id = ?1");
      for (const id of ids) stmt.run(id);
    } catch (e) {
      throw RaqeebahError.buffer(
        `could not clear delivered events: ${describe(e)}`,
      );
    }
  }

  /** Returns rows to the queue after a failed attempt. */
  nack(ids: readonly number[]): void {
    if (ids.length === 0) return;
    try {
      const stmt = this.db.prepare(
        "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL, attempts = attempts + 1 " +
          "  WHERE id = ?1",
      );
      for (const id of ids) stmt.run(id);
    } catch (e) {
      throw RaqeebahError.buffer(`could not release events: ${describe(e)}`);
    }
  }

  /** Releases everything this holder still has claimed. */
  releaseAll(): void {
    try {
      this.db
        .prepare(
          "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL WHERE claimed_by = ?1",
        )
        .run(this.token);
    } catch (e) {
      throw RaqeebahError.buffer(`could not release events: ${describe(e)}`);
    }
  }

  /**
   * Reclaims rows whose holder died without releasing them.
   *
   * This can cause a re-send: a process that delivered a batch and died before
   * deleting the rows leaves them claimed, and whoever sweeps them sends them
   * again. That is intended, and it is safe only because the stored payload —
   * including its timestamp — is resent byte for byte, so the server recognises
   * the duplicate and reports `inserted: false`.
   */
  sweepExpired(): number {
    try {
      return this.db
        .prepare(
          "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL " +
            "  WHERE claimed_at IS NOT NULL AND claimed_at < unixepoch() - ?1",
        )
        .run(LEASE_SECONDS).changes;
    } catch (e) {
      throw RaqeebahError.buffer(
        `could not reclaim stale events: ${describe(e)}`,
      );
    }
  }

  /**
   * Drops events too old for the server to accept, and trims the buffer to its
   * size bounds.
   *
   * Returns how many were discarded. Never silent: the count goes to the
   * `Reporter`, and the running total is kept in the buffer so a reader later
   * sees that lines are missing rather than inferring a quiet gap.
   */
  evict(): number {
    let dropped: number;
    try {
      dropped = this.db
        .prepare("DELETE FROM outbox WHERE created_at < unixepoch() - ?1")
        .run(MAX_AGE_SECONDS).changes;
    } catch (e) {
      throw RaqeebahError.buffer(
        `could not evict expired events: ${describe(e)}`,
      );
    }

    dropped += this.trimToBounds();

    if (dropped > 0) this.addDropped(dropped);
    return dropped;
  }

  /**
   * Enforces the size bounds by discarding the oldest `log` rows.
   *
   * Lifecycle events are never evicted. They are tiny, at most a few per run,
   * and they are the skeleton that makes a run legible at all — losing them to a
   * flood of log lines would leave runs that appear never to have started or
   * ended.
   */
  private trimToBounds(): number {
    try {
      const row = this.db
        .prepare(
          "SELECT count(*) AS rows, coalesce(sum(byte_len), 0) AS bytes FROM outbox",
        )
        .get();
      const rows = (row?.rows as number) ?? 0;
      const bytes = (row?.bytes as number) ?? 0;

      if (rows <= MAX_ROWS && bytes <= MAX_BYTES) return 0;

      const overRows = Math.max(rows - MAX_ROWS, 0);

      // Deleting oldest-first until the byte total is back under the ceiling
      // needs a running sum, which is what the window function gives us.
      return this.db
        .prepare(
          "DELETE FROM outbox WHERE status = ?1 AND id IN ( " +
            "  SELECT id FROM ( " +
            "    SELECT id, " +
            "           row_number() OVER (ORDER BY id) AS rank, " +
            "           sum(byte_len) OVER (ORDER BY id DESC " +
            "               ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS tail_bytes " +
            "      FROM outbox WHERE status = ?1 " +
            "  ) WHERE rank <= ?2 OR tail_bytes > ?3 " +
            ")",
        )
        .run(LOG, overRows, MAX_BYTES).changes;
    } catch (e) {
      throw RaqeebahError.buffer(`could not trim the buffer: ${describe(e)}`);
    }
  }

  pending(): number {
    try {
      const row = this.db.prepare("SELECT count(*) AS n FROM outbox").get();
      return (row?.n as number) ?? 0;
    } catch (e) {
      throw RaqeebahError.buffer(`could not measure the buffer: ${describe(e)}`);
    }
  }

  addDropped(n: number): void {
    try {
      this.db
        .prepare(
          "INSERT INTO meta (key, value) VALUES (?1, ?2) " +
            "ON CONFLICT (key) DO UPDATE SET value = CAST( " +
            "    CAST(value AS INTEGER) + CAST(excluded.value AS INTEGER) AS TEXT)",
        )
        .run(DROPPED_EVENTS, String(n));
    } catch (e) {
      throw RaqeebahError.buffer(
        `could not record dropped events: ${describe(e)}`,
      );
    }
  }

  droppedEvents(): number {
    try {
      const row = this.db
        .prepare("SELECT value FROM meta WHERE key = ?1")
        .get(DROPPED_EVENTS);
      return row ? Number.parseInt(row.value as string, 10) || 0 : 0;
    } catch (e) {
      throw RaqeebahError.buffer(
        `could not read the buffer counters: ${describe(e)}`,
      );
    }
  }

  close(): void {
    try {
      this.db.close();
    } catch {
      // Closing is best-effort: this runs on the way out, and a failure here
      // has nobody left to tell.
    }
  }

  /** Test-only: stands in for a second process holding the same file. */
  setTokenForTest(token: string): void {
    this.token = token;
  }

  /**
   * Test-only: the raw connection, so a test can age a row.
   *
   * The public surface has no way to backdate an event, and backdating is the
   * whole point of testing the age bound.
   */
  connectionForTest(): Database {
    return this.db;
  }
}

function describe(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
