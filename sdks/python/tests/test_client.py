import json
from typing import Any

import pytest

from raqeebah import FlushTimeout, Raqeebah
from raqeebah._event import MAX_MESSAGE_BYTES


def recorded(raqeebah: Raqeebah) -> list[dict[str, Any]]:
    """Everything recorded so far, in order."""
    return [json.loads(p) for p in raqeebah._test_buffer.claim(10_000).payloads]


def test_connecting_announces_the_ambient_run_and_never_ends_it(
    raqeebah: Raqeebah,
) -> None:
    """A process that is still running has not succeeded or failed, and the server
    reports a run with no terminal event as ``open``. Emitting ``success`` at
    shutdown would be asserting an outcome nobody measured."""
    raqeebah.log("one")

    events = recorded(raqeebah)
    assert len(events) == 2
    assert events[0]["status"] == "init"
    assert events[0]["run_id"] == raqeebah.run_id
    assert events[0]["metadata"]["sdk"] == "python"
    assert events[1]["status"] == "log"
    assert events[1]["run_id"] == raqeebah.run_id

    assert not any(e["status"] in ("success", "failure", "finished") for e in events), (
        "the ambient run must be left open"
    )


def test_events_are_numbered_in_the_sdk_namespace(raqeebah: Raqeebah) -> None:
    """The namespace that keeps SDK keys out of the CLI's key space, and it is the
    same ``sdk`` all three clients use."""
    raqeebah.log("a")
    raqeebah.log("b")

    assert [e["idempotency_key"] for e in recorded(raqeebah)] == [
        "sdk.0",
        "sdk.1",
        "sdk.2",
    ]


def test_a_run_is_announced_with_its_name_and_ends_as_a_success(
    raqeebah: Raqeebah,
) -> None:
    run = raqeebah.run("nightly-report")
    run.log("fetching rows")
    run.success()

    mine = [e for e in recorded(raqeebah) if e["run_id"] == run.id]

    assert len(mine) == 3
    assert mine[0]["status"] == "init"
    assert mine[0]["metadata"]["name"] == "nightly-report"
    assert mine[1]["status"] == "log"
    assert mine[2]["status"] == "success"

    # A run numbers from zero independently of the ambient run, which is safe
    # because the run id is a fresh UUID.
    assert mine[0]["idempotency_key"] == "sdk.0"
    assert mine[2]["idempotency_key"] == "sdk.2"
    assert run.id != raqeebah.run_id


def test_a_failure_carries_its_reason_as_the_message(raqeebah: Raqeebah) -> None:
    """The reason goes in ``message`` rather than metadata so it is reachable by
    ordinary message search, which is where someone looking for a failure will
    start."""
    run = raqeebah.run("upload-invoices")
    run.failure_with("billing API refused the batch", {"status": 502})

    terminal = recorded(raqeebah)[-1]
    assert terminal["status"] == "failure"
    assert terminal["message"] == "billing API refused the batch"
    assert terminal["metadata"]["status"] == 502


def test_a_run_cannot_be_ended_twice(raqeebah: Raqeebah) -> None:
    """Rust's ``success`` and ``failure`` consume the run, so a second terminal
    event does not compile. Python cannot express that, so the run refuses
    instead — the server's ``one_lifecycle_event_per_run`` index would reject it
    anyway, and buffering an event that can never be accepted is a bisection
    nobody needs."""
    run = raqeebah.run("job")
    run.success()
    run.failure("second thoughts")

    mine = [e for e in recorded(raqeebah) if e["run_id"] == run.id]
    assert [e["status"] for e in mine] == ["init", "success"]


def test_track_as_a_decorator_records_success_and_returns_the_value(
    raqeebah: Raqeebah,
) -> None:
    """``track`` must return the caller's value untouched — it is watching the
    work, not participating in it."""

    @raqeebah.track("job")
    def work(a: int, b: int) -> int:
        return a + b

    assert work(40, 2) == 42
    assert recorded(raqeebah)[-1]["status"] == "success"


def test_track_as_a_decorator_opens_a_fresh_run_per_call(
    raqeebah: Raqeebah,
) -> None:
    """The bug a context manager reused as a decorator would otherwise have: the
    second call re-entering the first call's run, so two executions share one
    record and the second's ``success`` is refused as a duplicate."""

    @raqeebah.track("job")
    def work() -> None:
        return None

    work()
    work()

    runs = {e["run_id"] for e in recorded(raqeebah)}
    # The ambient run, plus one per call.
    assert len(runs) == 3


def test_track_as_a_context_manager_yields_the_run(raqeebah: Raqeebah) -> None:
    with raqeebah.track("job") as run:
        run.log("half way")

    mine = [e for e in recorded(raqeebah) if e["run_id"] == run.id]
    assert [e["status"] for e in mine] == ["init", "log", "success"]


def test_track_records_failure_and_re_raises_the_callers_error(
    raqeebah: Raqeebah,
) -> None:
    thrown = ValueError("gateway timeout")

    @raqeebah.track("job")
    def work() -> None:
        raise thrown

    with pytest.raises(ValueError) as caught:
        work()
    # The caller's own exception object, not a wrapper Raqeebah invented.
    assert caught.value is thrown

    terminal = recorded(raqeebah)[-1]
    assert terminal["status"] == "failure"
    assert terminal["message"] == "gateway timeout"


def test_track_describes_an_exception_with_no_message(raqeebah: Raqeebah) -> None:
    """An empty line in the register would say nothing at all; the type at least
    says which failure it was."""

    class ShardLocked(Exception):
        pass

    with pytest.raises(ShardLocked), raqeebah.track("job"):
        raise ShardLocked

    assert recorded(raqeebah)[-1]["message"] == "ShardLocked"


def test_track_refuses_a_coroutine_function(raqeebah: Raqeebah) -> None:
    """Calling one returns a coroutine immediately, so the run would be recorded
    as a success before the work had started — a silently wrong result, which is
    the one thing this SDK exists not to produce."""
    with pytest.raises(TypeError, match="coroutine"):

        @raqeebah.track("job")
        async def work() -> None:  # pragma: no cover - never called
            return None


def test_log_returns_only_once_the_event_is_committed(raqeebah: Raqeebah) -> None:
    """If it returned before the commit, a crash in the next instant would lose an
    event the caller was told was safe — which is the failure the durable buffer
    exists to prevent."""
    raqeebah.log("committed?")

    # No sleep, no polling: if the call returned, the row is there.
    assert raqeebah._test_buffer.pending() == 2


def test_flushing_an_empty_buffer_returns_at_once(raqeebah: Raqeebah) -> None:
    buffer = raqeebah._test_buffer
    buffer.ack(buffer.claim(10_000).ids)

    raqeebah.flush(5.0)


def test_a_flush_that_cannot_drain_times_out_and_says_what_is_left(
    raqeebah: Raqeebah,
) -> None:
    """With no sender draining it, a flush cannot succeed — and must give up on
    time rather than hang, saying how much is still waiting."""
    raqeebah.log("stuck")

    with pytest.raises(FlushTimeout) as caught:
        raqeebah.flush(0.1)
    assert caught.value.pending == 2


def test_an_oversized_message_is_truncated_before_it_is_buffered(
    raqeebah: Raqeebah,
) -> None:
    """``bad_request`` is not retryable, so an untruncated message would sit at
    the head of the queue forever."""
    raqeebah.log("x" * (MAX_MESSAGE_BYTES + 50))

    logged = recorded(raqeebah)[-1]
    assert len(logged["message"].encode("utf-8")) == MAX_MESSAGE_BYTES
    assert logged["metadata"]["truncated"] is True


def test_event_records_an_arbitrary_status_with_or_without_a_message(
    raqeebah: Raqeebah,
) -> None:
    """The escape hatch, for anything the shaped methods do not cover."""
    raqeebah.event("finished", None, {"exit_code": 0})
    raqeebah.event("failure", "the disk filled", {"free_bytes": 0})

    events = recorded(raqeebah)
    assert events[1]["status"] == "finished"
    assert "message" not in events[1]
    assert events[1]["metadata"]["exit_code"] == 0
    assert events[2]["status"] == "failure"
    assert events[2]["message"] == "the disk filled"


def test_records_from_many_threads_are_numbered_exactly_once(
    raqeebah: Raqeebah,
) -> None:
    """The sequence is handed out across threads, so two of them must never get
    the same number — a collision on ``(run_id, idempotency_key)`` would have one
    side's event silently swallowed as a duplicate."""
    import threading

    def work() -> None:
        for _ in range(50):
            raqeebah.log("concurrent")

    threads = [threading.Thread(target=work) for _ in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()

    keys = [e["idempotency_key"] for e in recorded(raqeebah)]
    assert len(keys) == 201
    assert len(set(keys)) == 201


def test_a_reporter_missing_a_callback_is_refused_at_connect() -> None:
    """``Reporter`` is a Protocol with docstring-only bodies, so an object missing
    a method type-checks fine and then raises ``AttributeError`` deep inside the
    sender thread, long after the mistake and only if that particular thing ever
    goes wrong. Rust and Node catch it at compile time; this catches it at
    ``connect``, beside the API-key check and for the same reason.
    """
    from raqeebah._client import _check_reporter
    from raqeebah._errors import ConfigError

    class Partial:
        def buffer_failed(self, message: str) -> None: ...
        def discarded(self, error: object) -> None: ...
        def failing(self, trouble: object, message: str) -> None: ...
        def recovered(self) -> None: ...
        def fatal(self, error: object) -> None: ...
        def flush_timeout(self, timeout: float) -> None: ...

    with pytest.raises(ConfigError, match="evicted"):
        _check_reporter(Partial())
