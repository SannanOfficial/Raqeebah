import json
from pathlib import Path

from raqeebah._buffer import EventBuffer
from raqeebah._event import FINISHED, INIT, LOG, Event, lifecycle_event, serialise

SERVICE_ID = "6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30"


def log_event(run: str, n: int) -> Event:
    return lifecycle_event("cli", run, n, LOG, {})


def insert_aged(
    buffer: EventBuffer, status: str, age_seconds: int, byte_len: int
) -> None:
    """A row of a given status and age, written straight to the table.

    The public surface has no way to backdate an event, and backdating is the
    whole point of testing the age bound.
    """
    buffer._connection_for_test().execute(
        "INSERT INTO outbox (run_id, status, payload, byte_len, created_at) "
        "VALUES ('r', ?, '{}', ?, unixepoch() - ?)",
        (status, byte_len, age_seconds),
    )


def test_ack_deletes_exactly_what_was_delivered(buffer: EventBuffer) -> None:
    buffer.enqueue_all([log_event("r", n) for n in range(5)])

    claimed = buffer.claim(3)
    assert len(claimed.ids) == 3
    buffer.ack(claimed.ids[:2])
    assert buffer.pending() == 3


def test_nack_returns_rows_to_the_queue(buffer: EventBuffer) -> None:
    buffer.enqueue_all([log_event("r", 0)])

    claimed = buffer.claim(10)
    assert not buffer.claim(10), "still claimed"

    buffer.nack(claimed.ids)
    assert len(buffer.claim(10).ids) == 1


def test_two_holders_never_claim_the_same_row(buffer: EventBuffer) -> None:
    """Two invocations of the same process share one buffer file. If their claims
    could overlap, both would send the same events and one would delete rows the
    other was still using."""
    buffer.enqueue_all([log_event("r", n) for n in range(4)])

    buffer._set_token_for_test("aaaa")
    first = buffer.claim(2)
    buffer._set_token_for_test("bbbb")
    second = buffer.claim(10)

    assert len(first.ids) == 2
    assert len(second.ids) == 2
    assert not set(first.ids) & set(second.ids)


def test_claiming_takes_the_oldest_rows_first(buffer: EventBuffer) -> None:
    """Oldest-first is what makes leftovers from a previous invocation drain
    ahead of this run's own events, without a separate code path."""
    buffer.enqueue_all([log_event("r", n) for n in range(5)])

    keys = [json.loads(p)["idempotency_key"] for p in buffer.claim(2).payloads]
    assert keys == ["cli.0", "cli.1"]


def test_claiming_returns_the_payload_exactly_as_stored(buffer: EventBuffer) -> None:
    """The payload is what gets resent, byte for byte, on every attempt. If it
    were re-serialised between attempts the timestamp's formatting could differ,
    and ``UNIQUE (run_id, idempotency_key, timestamp)`` would insert a duplicate
    rather than recognising the retry."""
    event = lifecycle_event("cli", "run-1", 0, INIT, {"pid": 9})
    expected = serialise(event)
    buffer.enqueue_all([event])

    assert buffer.claim(1).payloads[0] == expected


def test_the_dropped_counter_accumulates(buffer: EventBuffer) -> None:
    assert buffer.dropped_events() == 0
    buffer.add_dropped(3)
    buffer.add_dropped(4)
    assert buffer.dropped_events() == 7


def test_enqueueing_is_one_transaction(buffer: EventBuffer) -> None:
    """The whole batch lands or none of it does. A partial commit would leave
    some callers told their event was safe when the transaction rolled back
    underneath them."""
    buffer.enqueue_all([log_event("r", n) for n in range(300)])
    assert buffer.pending() == 300

    buffer.enqueue_all([])
    assert buffer.pending() == 300, "an empty batch is a no-op"


def test_a_durable_buffer_is_service_id_dot_db_and_survives_a_restart(
    tmp_path: Path,
) -> None:
    """One database per service, named exactly as the Rust and Node SDKs name it,
    so the three are interchangeable on disk — and so a service that switches
    still delivers whatever the previous client had buffered."""
    buffer = EventBuffer.open(tmp_path, SERVICE_ID)
    try:
        buffer.enqueue_all([log_event("r", 0)])
        assert buffer.pending() == 1
    finally:
        buffer.close()

    assert (tmp_path / f"{SERVICE_ID}.db").exists()

    reopened = EventBuffer.open(tmp_path, SERVICE_ID)
    try:
        assert reopened.pending() == 1
        assert json.loads(reopened.claim(1).payloads[0])["run_id"] == "r"
    finally:
        reopened.close()


def test_the_outbox_schema_is_the_one_the_other_sdks_write(tmp_path: Path) -> None:
    """The on-disk format is a contract between three clients, and nothing but
    this says so.

    A service that moves from the Rust or Node SDK to this one must still deliver
    whatever the previous client had buffered — I have driven that end to end,
    handing a buffer the Node SDK stranded to this one and watching it drain. What
    a running check can still do is pin the shape, so a column renamed here fails
    loudly rather than quietly producing a file the other two cannot read.
    """
    buffer = EventBuffer.open(tmp_path, SERVICE_ID)
    try:
        columns = {
            row[1]: row[2]
            for row in buffer._db.execute("PRAGMA table_info(outbox)").fetchall()
        }
    finally:
        buffer.close()

    assert columns == {
        "id": "INTEGER",
        "run_id": "TEXT",
        "status": "TEXT",
        "payload": "TEXT",
        "byte_len": "INTEGER",
        "claimed_by": "TEXT",
        "claimed_at": "INTEGER",
        "attempts": "INTEGER",
        "created_at": "INTEGER",
    }


def test_opening_creates_the_directory(tmp_path: Path) -> None:
    nested = tmp_path / "var" / "lib" / "myapp"
    buffer = EventBuffer.open(nested, SERVICE_ID)
    try:
        assert nested.is_dir()
    finally:
        buffer.close()


def test_the_sweep_reclaims_past_the_lease_and_not_before(buffer: EventBuffer) -> None:
    """The lease is what makes a crashed process recoverable. Without the sweep
    its rows stay claimed forever, so events that were buffered successfully are
    never sent — the loss the durable buffer exists to prevent, reached by
    another road."""
    buffer.enqueue_all([log_event("r", 0)])
    buffer.claim(10)

    assert buffer.sweep_expired() == 0, "still within the lease"

    # Age the claim past the lease, as a dead holder's would be.
    buffer._connection_for_test().execute(
        "UPDATE outbox SET claimed_at = unixepoch() - ?", (121,)
    )

    assert buffer.sweep_expired() == 1
    assert len(buffer.claim(10).ids) == 1, "claimable again"


def test_release_all_frees_only_this_holders_rows(buffer: EventBuffer) -> None:
    buffer.enqueue_all([log_event("r", n) for n in range(4)])

    buffer._set_token_for_test("aaaa")
    buffer.claim(2)
    buffer._set_token_for_test("bbbb")
    buffer.claim(2)

    buffer.release_all()

    # Only bbbb's two came back.
    assert len(buffer.claim(10).ids) == 2


def test_events_too_old_to_be_accepted_are_evicted(buffer: EventBuffer) -> None:
    """Older than the server's acceptance window, so it could never be delivered
    — it would sit at the head of the queue being refused as ``bad_request``,
    which is not retryable."""
    insert_aged(buffer, LOG, 8 * 24 * 3600, 10)
    insert_aged(buffer, LOG, 60, 10)

    assert buffer.evict() == 1
    assert buffer.pending() == 1
    assert buffer.dropped_events() == 1


def test_eviction_drops_log_rows_and_never_lifecycle_rows(buffer: EventBuffer) -> None:
    """The one rule that makes a bounded buffer survivable: a flood of log lines
    must not take the events that say a run started and ended."""
    insert_aged(buffer, INIT, 60, 10)
    # Past MAX_ROWS (100,000) by enough to force a trim.
    buffer.enqueue_all([log_event("r", 0) for _ in range(100_050)])
    insert_aged(buffer, FINISHED, 60, 10)

    dropped = buffer.evict()
    assert dropped >= 50, f"expected the overflow to be trimmed, got {dropped}"

    lifecycle = (
        buffer._connection_for_test()
        .execute("SELECT count(*) FROM outbox WHERE status <> 'log'")
        .fetchone()[0]
    )
    assert lifecycle == 2, "init and finished must survive"


def test_eviction_of_a_healthy_buffer_drops_nothing(buffer: EventBuffer) -> None:
    buffer.enqueue_all([log_event("r", 0)])
    assert buffer.evict() == 0
    assert buffer.pending() == 1
    assert buffer.dropped_events() == 0
