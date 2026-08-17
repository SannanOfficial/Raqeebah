"""The SQLite outbox unsent events wait in.

A port of ``crates/core/src/buffer.rs``, schema and statements verbatim, so the
file is interchangeable with the one the Rust and Node clients write.
"""

from __future__ import annotations

import contextlib
import os
import secrets
import sqlite3
import threading
from dataclasses import dataclass, field
from pathlib import Path

from ._errors import BufferFailure
from ._event import LOG, Event, serialise

_SCHEMA = """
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
"""

_DROPPED_EVENTS = "dropped_events"

_LEASE_SECONDS = 120
"""How long a claim is honoured before another process may take the rows back.

Comfortably above the sender's 30-second per-attempt timeout, so a slow request
is never mistaken for a dead process.
"""

_MAX_AGE_SECONDS = 7 * 24 * 3600
"""The server rejects timestamps more than 90 days old with ``bad_request``, and
``bad_request`` is not retryable — such a row would sit at the head of the queue
forever. Seven days keeps a wide margin and bounds how stale a delivered event
can be.
"""

_MAX_ROWS = 100_000
_MAX_BYTES = 256 * 1024 * 1024


@dataclass(frozen=True)
class Claimed:
    ids: list[int] = field(default_factory=list)
    payloads: list[str] = field(default_factory=list)

    def __bool__(self) -> bool:
        return bool(self.ids)


class EventBuffer:
    """One outbox, shared between the producer threads and the sender thread.

    Every method takes the lock for the length of one statement. That is Rust's
    ``Arc<Mutex<Buffer>>``, and it is also what ``check_same_thread=False``
    obliges us to provide: sqlite3 only lifts its own thread check, it does not
    make the connection safe to use concurrently.
    """

    def __init__(self, connection: sqlite3.Connection) -> None:
        self._db = connection
        self._lock = threading.Lock()
        # Random per process, not the pid. Pids are reused, and a reused pid
        # would let a fresh process delete rows a dead one had claimed —
        # silently dropping events that were never sent.
        self._token = secrets.token_hex(16)

    @classmethod
    def open(cls, directory: str | os.PathLike[str], service_id: str) -> EventBuffer:
        """Open the buffer for one service.

        One database per service: batches are per-service anyway (the
        ``x-service-id`` header identifies exactly one), so a shared file would
        need service partitioning in every query and would serialise unrelated
        senders against each other. The name is the one the Rust and Node clients
        use, so the three are interchangeable on disk.
        """
        path = Path(directory)
        try:
            path.mkdir(parents=True, exist_ok=True)
        except OSError as e:
            raise BufferFailure(
                f"could not create the buffer directory {path}: {e}"
            ) from e

        file = path / f"{service_id}.db"
        try:
            db = sqlite3.connect(
                str(file), check_same_thread=False, isolation_level=None
            )
            db.execute("PRAGMA journal_mode = WAL")
            db.execute("PRAGMA synchronous = NORMAL")
            db.execute("PRAGMA busy_timeout = 5000")
            db.executescript(_SCHEMA)
        except sqlite3.Error as e:
            raise BufferFailure(f"could not prepare {file}: {e}") from e

        return cls(db)

    @classmethod
    def in_memory(cls) -> EventBuffer:
        """A buffer with no file behind it.

        Here because an application may not be allowed to write beside itself.
        The cost is the whole point of the durable buffer: unsent events die with
        the process. That has to be a choice someone makes, never a default they
        stumble into.
        """
        db = sqlite3.connect(":memory:", check_same_thread=False, isolation_level=None)
        db.executescript(_SCHEMA)
        return cls(db)

    def enqueue_all(self, events: list[Event]) -> None:
        """Persist events in one transaction.

        The whole batch lands or none of it does. Serialised exactly once, here;
        every later attempt resends these bytes unchanged — see ``batch_body``.
        """
        if not events:
            return

        rows = [
            (e.run_id, e.status, payload, len(payload.encode("utf-8")))
            for e, payload in ((e, serialise(e)) for e in events)
        ]

        with self._lock:
            try:
                self._db.execute("BEGIN IMMEDIATE")
                self._db.executemany(
                    "INSERT INTO outbox "
                    "  (run_id, status, payload, byte_len, created_at) "
                    "VALUES (?, ?, ?, ?, unixepoch())",
                    rows,
                )
                self._db.execute("COMMIT")
            except sqlite3.Error as e:
                # Without this the connection stays inside a failed transaction
                # and every later write fails too, turning one bad row into a
                # dead buffer.
                with contextlib.suppress(sqlite3.Error):
                    self._db.execute("ROLLBACK")
                raise BufferFailure(f"could not buffer events: {e}") from e

    def claim(self, limit: int) -> Claimed:
        """Take up to ``limit`` available rows, oldest first.

        Oldest-first is what makes leftovers from a previous invocation drain
        ahead of this run's own events without a separate code path.

        The subquery form is required: ``UPDATE … ORDER BY … LIMIT`` needs
        ``SQLITE_ENABLE_UPDATE_DELETE_LIMIT``, which is not compiled into the
        SQLite CPython ships against.
        """
        with self._lock:
            try:
                rows = self._db.execute(
                    "UPDATE outbox SET claimed_by = ?, claimed_at = unixepoch() "
                    "  WHERE id IN (SELECT id FROM outbox WHERE claimed_by IS NULL "
                    "                ORDER BY id LIMIT ?) "
                    "RETURNING id, payload",
                    (self._token, limit),
                ).fetchall()
            except sqlite3.Error as e:
                raise BufferFailure(f"could not claim events: {e}") from e

        return Claimed(ids=[r[0] for r in rows], payloads=[r[1] for r in rows])

    def ack(self, ids: list[int]) -> None:
        """Delete delivered rows. Only ever called on a 2xx.

        Note that ``inserted: false`` in a batch result is success — it means the
        server already had that event. Treating it as a failure would resend
        forever.
        """
        if not ids:
            return
        with self._lock:
            try:
                self._db.executemany(
                    "DELETE FROM outbox WHERE id = ?", [(i,) for i in ids]
                )
            except sqlite3.Error as e:
                raise BufferFailure(f"could not clear delivered events: {e}") from e

    def nack(self, ids: list[int]) -> None:
        """Return rows to the queue after a failed attempt."""
        if not ids:
            return
        with self._lock:
            try:
                self._db.executemany(
                    "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL, "
                    "  attempts = attempts + 1 WHERE id = ?",
                    [(i,) for i in ids],
                )
            except sqlite3.Error as e:
                raise BufferFailure(f"could not release events: {e}") from e

    def release_all(self) -> None:
        """Release everything this holder still has claimed."""
        with self._lock:
            try:
                self._db.execute(
                    "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL "
                    "  WHERE claimed_by = ?",
                    (self._token,),
                )
            except sqlite3.Error as e:
                raise BufferFailure(f"could not release events: {e}") from e

    def sweep_expired(self) -> int:
        """Reclaim rows whose holder died without releasing them.

        This can cause a re-send: a process that delivered a batch and died
        before deleting the rows leaves them claimed, and whoever sweeps them
        sends them again. That is intended, and it is safe only because the
        stored payload — including its timestamp — is resent byte for byte, so
        the server recognises the duplicate and reports ``inserted: false``.
        """
        with self._lock:
            try:
                return self._db.execute(
                    "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL "
                    "  WHERE claimed_at IS NOT NULL AND claimed_at < unixepoch() - ?",
                    (_LEASE_SECONDS,),
                ).rowcount
            except sqlite3.Error as e:
                raise BufferFailure(f"could not reclaim stale events: {e}") from e

    def evict(self) -> int:
        """Drop events too old for the server to accept, and trim to the size
        bounds.

        Returns how many were discarded. Never silent: the count goes to the
        ``Reporter``, and the running total is kept here so a reader later sees
        that lines are missing rather than inferring a quiet gap.
        """
        with self._lock:
            try:
                dropped = self._db.execute(
                    "DELETE FROM outbox WHERE created_at < unixepoch() - ?",
                    (_MAX_AGE_SECONDS,),
                ).rowcount
                dropped += self._trim_to_bounds()
            except sqlite3.Error as e:
                raise BufferFailure(f"could not evict expired events: {e}") from e

        if dropped > 0:
            self.add_dropped(dropped)
        return dropped

    def _trim_to_bounds(self) -> int:
        """Enforce the size bounds by discarding the oldest ``log`` rows.

        Lifecycle events are never evicted. They are tiny, at most a few per run,
        and they are the skeleton that makes a run legible at all — losing them
        to a flood of log lines would leave runs that appear never to have
        started or ended.

        Called with the lock already held.
        """
        rows, byte_total = self._db.execute(
            "SELECT count(*), coalesce(sum(byte_len), 0) FROM outbox"
        ).fetchone()

        if rows <= _MAX_ROWS and byte_total <= _MAX_BYTES:
            return 0

        over_rows = max(rows - _MAX_ROWS, 0)

        # Deleting oldest-first until the byte total is back under the ceiling
        # needs a running sum, which is what the window function gives us.
        return self._db.execute(
            "DELETE FROM outbox WHERE status = ?1 AND id IN ( "
            "  SELECT id FROM ( "
            "    SELECT id, "
            "           row_number() OVER (ORDER BY id) AS rank, "
            "           sum(byte_len) OVER (ORDER BY id DESC "
            "               ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) "
            "               AS tail_bytes "
            "      FROM outbox WHERE status = ?1 "
            "  ) WHERE rank <= ?2 OR tail_bytes > ?3 "
            ")",
            (LOG, over_rows, _MAX_BYTES),
        ).rowcount

    def pending(self) -> int:
        with self._lock:
            try:
                return int(
                    self._db.execute("SELECT count(*) FROM outbox").fetchone()[0]
                )
            except sqlite3.Error as e:
                raise BufferFailure(f"could not measure the buffer: {e}") from e

    def add_dropped(self, n: int) -> None:
        with self._lock:
            try:
                self._db.execute(
                    "INSERT INTO meta (key, value) VALUES (?, ?) "
                    "ON CONFLICT (key) DO UPDATE SET value = CAST( "
                    "    CAST(value AS INTEGER) + "
                    "    CAST(excluded.value AS INTEGER) AS TEXT)",
                    (_DROPPED_EVENTS, str(n)),
                )
            except sqlite3.Error as e:
                raise BufferFailure(f"could not record dropped events: {e}") from e

    def dropped_events(self) -> int:
        with self._lock:
            try:
                row = self._db.execute(
                    "SELECT value FROM meta WHERE key = ?", (_DROPPED_EVENTS,)
                ).fetchone()
            except sqlite3.Error as e:
                raise BufferFailure(f"could not read the buffer counters: {e}") from e

        if row is None:
            return 0
        try:
            return int(row[0])
        except ValueError:
            return 0

    def close(self) -> None:
        # Best-effort: this runs on the way out, and a failure here has nobody
        # left to tell.
        with self._lock, contextlib.suppress(sqlite3.Error):
            self._db.close()

    def _connection_for_test(self) -> sqlite3.Connection:
        """The raw connection, so a test can age a row.

        The public surface has no way to backdate an event, and backdating is
        the whole point of testing the age bound.
        """
        return self._db

    def _set_token_for_test(self, token: str) -> None:
        """Stand in for a second process holding the same file."""
        self._token = token
