"""The thread that hands buffered events to the server.

A port of ``crates/core/src/sender.rs``. Rust runs this on a thread because its
buffer and HTTP client are blocking; here it is a thread for the same reason,
which makes this the most literal of the three ports.
"""

from __future__ import annotations

import contextlib
import enum
import secrets
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass
from typing import Protocol, runtime_checkable

from ._buffer import EventBuffer
from ._errors import RaqeebahError, ServerError, classify
from ._event import MAX_BATCH_BYTES, MAX_BATCH_EVENTS, batch_body, pack
from ._transport import Credential, Transport

_BATCH_PATH = "/events/batch"

_FLUSH_INTERVAL = 0.1

_DRAIN_BACKOFF = 0.25
"""The shortest gap between attempts while draining. Long enough that a failing
server is not hammered, short enough that a ten-second flush still gets tens of
chances at a server that is coming back up."""

_RECOVERY_QUIET = 5.0
"""How long delivery must go untroubled before recovery is announced."""

_MAINTENANCE_INTERVAL = 60.0
"""How often the buffer is swept and trimmed while the sender is idle.

The CLI does this once, at startup, because a ``raqeebah run`` invocation is
short. A sender embedded in a service can run for months, and startup-only
maintenance would leave exactly the unbounded growth the bounds exist to stop. A
minute is far below the lease and the age ceiling, so nothing is ever reclaimed
or dropped late for want of a pass.
"""

_BASE_BACKOFF = 0.5
_MAX_BACKOFF = 60.0


class Trouble(enum.Enum):
    """Which kind of trouble delivery is in.

    The two read very differently to whoever is watching: one means the server is
    refusing to keep up, the other means it is not answering at all.
    """

    THROTTLED = "throttled"
    UNREACHABLE = "unreachable"


@runtime_checkable
class Reporter(Protocol):
    """Where the sender's diagnostics go.

    The sender learns things nobody asked it about — that the server is
    unreachable, that a credential was refused, that an event was dropped — and
    they have to reach a human somehow. A library embedded in someone else's
    process owns no output of its own, so the destination is the caller's to
    decide.

    Every method is called from the sender thread while the application runs, so
    none of them should block on a lock the application might hold.
    """

    def buffer_failed(self, message: str) -> None:
        """The buffer could not be read or written. The sender stops after this."""

    def discarded(self, error: ServerError) -> None:
        """One event the server will never accept, dropped so the queue can move."""

    def evicted(self, count: int) -> None:
        """Events dropped to keep the buffer inside its age and size bounds.

        Not a failure — it is the buffer doing what it was built to do — but it
        costs events, and an event this project drops is never dropped quietly.
        """

    def failing(self, trouble: Trouble, message: str) -> None:
        """Delivery has started failing. Called once per episode, not per attempt."""

    def recovered(self) -> None:
        """Delivery is working again, after a quiet period."""

    def fatal(self, error: ServerError) -> None:
        """The credential was refused. Nothing further will be sent."""

    def flush_timeout(self, timeout: float) -> None:
        """A flush gave up before the buffer had drained."""


class Episode:
    """Reports trouble once per episode, not once per attempt.

    A sender that reports a retry every second during an outage is worse than the
    outage. Its own class because the rule is easy to state and easy to break by
    tidying, and because it is the one part of the send loop worth asserting
    without a socket, a buffer or a server.
    """

    def __init__(self, reporter: Reporter, quiet: float = _RECOVERY_QUIET) -> None:
        self._reporter = reporter
        self._quiet = quiet
        self._failing = False
        self._last_trouble: float | None = None

    def failing(self, trouble: Trouble, message: str) -> None:
        self._last_trouble = time.monotonic()

        if self._failing:
            return
        self._failing = True

        self._reporter.failing(trouble, message)

    def recovered(self) -> None:
        """Recovery is only announced after a quiet period, which matters under
        throttling: a rate-limited sender alternates refusal and success many
        times a second, and a strictly edge-triggered pair would turn that into
        exactly the flood this exists to prevent."""
        if not self._failing:
            return
        if (
            self._last_trouble is not None
            and time.monotonic() - self._last_trouble < self._quiet
        ):
            return
        self._failing = False
        self._last_trouble = None
        self._reporter.recovered()


class Attempt(enum.Enum):
    DELIVERED = "delivered"
    # The server refused this batch's *content*. Retrying it unchanged would fail
    # identically, so it must be narrowed rather than repeated.
    MALFORMED = "malformed"
    FATAL = "fatal"
    TRANSIENT = "transient"


@dataclass(frozen=True)
class AttemptResult:
    """What one attempted batch did.

    A dataclass rather than the tuple this was, because the server's
    ``Retry-After`` would have been a fourth positional element and every call
    site would have had to be read twice to know which was which.
    """

    outcome: Attempt
    error: ServerError | None = None
    message: str = ""
    #: What the server's ``Retry-After`` asked for, in whole seconds. ``None``
    #: for a transport failure, which has no response to read a header from.
    retry_after: int | None = None


class SendError(Exception):
    """Worth trying again, or not.

    ``throttled`` separates "the server said slow down" from "the server did not
    answer". They read very differently to whoever is watching, and they now wait
    differently too: only a throttle arrives with a ``Retry-After``.
    """

    def __init__(
        self,
        kind: str,
        message: str,
        server_error: ServerError | None = None,
        retry_after: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.server_error = server_error
        #: Only a throttle arrives with one, and honouring it beats guessing — so
        #: the two retryable kinds now differ in how long they wait as well as in
        #: how they read to whoever is watching.
        self.retry_after = retry_after


@runtime_checkable
class BatchSink(Protocol):
    """The two effects the bisection needs, named so the algorithm can be tested
    without a socket, a buffer or a server."""

    def attempt(self, ids: list[int], payloads: list[str]) -> AttemptResult: ...

    def discard(self, event_id: int, error: ServerError) -> None: ...


def bisect(sink: BatchSink, ids: list[int], payloads: list[str]) -> None:
    """Deliver a slice, halving it on a content rejection until the offending
    event is alone, then dropping just that one.

    Without this, one over-long line or out-of-window timestamp makes the server
    reject every batch it lands in, forever, and every event behind it in the
    queue is stuck. Bounded at about seven extra requests for a batch of a
    hundred, and only in the pathological case.
    """
    if not ids:
        return

    result = sink.attempt(ids, payloads)

    if result.outcome is Attempt.DELIVERED:
        return

    if result.outcome is Attempt.FATAL:
        assert result.error is not None
        raise SendError("fatal", str(result.error), result.error)

    if result.outcome is Attempt.TRANSIENT:
        # The wire code is on the front of the rendered error, which is what
        # tells a throttle from an outage. Deliberately still a string test
        # rather than a second field: a transport failure carries no code at all,
        # so this is the one check that classifies both without a separate path
        # for each.
        kind = "throttled" if result.message.startswith("rate_limited") else "transient"
        raise SendError(kind, result.message, retry_after=result.retry_after)

    assert result.error is not None
    if len(ids) == 1:
        sink.discard(ids[0], result.error)
        return

    mid = len(ids) // 2
    bisect(sink, ids[:mid], payloads[:mid])
    bisect(sink, ids[mid:], payloads[mid:])


def wait_for(attempt: int, retry_after: int | None) -> float:
    """How long to wait before the next attempt.

    Without a hint this is the old behaviour: an exponential delay drawn down by
    full jitter. With one, the server has said precisely when to come back, so
    that figure is honoured as a floor and the jitter shrinks to a spread on top
    of it — enough that a fleet given the same answer does not return in
    lockstep, small enough that it is still the wait that was asked for.
    """
    if retry_after is None:
        return jitter(delay_for(attempt))
    return retry_after + jitter(_BASE_BACKOFF)


def delay_for(attempt: int) -> float:
    return min(_BASE_BACKOFF * (2 ** min(attempt, 31)), _MAX_BACKOFF)


def jitter(delay: float) -> float:
    """Full jitter: a delay drawn uniformly from ``[0, delay]``.

    Not decoration. Many hosts running the same job will all fail against a
    restarting server at the same instant, and a fixed backoff makes them retry
    in lockstep — turning a restart into a repeating thundering herd.

    ``secrets`` rather than ``random`` so the draw is independent of any seed the
    application set for its own reasons.
    """
    if delay <= 0:
        return 0.0
    return delay * (secrets.randbelow(1_000_001) / 1_000_000)


class Sender:
    """The send loop and its thread."""

    def __init__(
        self,
        buffer: EventBuffer,
        transport: Transport,
        credential: Credential,
        reporter: Reporter,
    ) -> None:
        self._buffer = buffer
        self._transport = transport
        self._credential = credential
        self._reporter = reporter
        self._episode = Episode(reporter)

        self._attempt_count = 0
        # `None` until the first idle moment, so the first pass runs promptly
        # rather than a minute in.
        self._last_maintenance: float | None = None
        self._flushing = threading.Event()
        self._stopped = threading.Event()

        # A daemon thread, deliberately. The interpreter must never wait on this
        # to exit — that is the same property Rust gets free (a thread does not
        # hold `main` open) and that the Node port had to build by hand.
        self._thread = threading.Thread(
            target=self._run, name="raqeebah-sender", daemon=True
        )

    def start(self) -> None:
        self._thread.start()

    def gave_up(self) -> bool:
        """True once the sender has given up — a credential the server refuses, or
        a buffer it cannot read. The events are still on disk either way."""
        return self._stopped.is_set()

    def flush_and_join(self, timeout: float) -> None:
        """Ask the sender to drain and wait for it, up to ``timeout``.

        A bounded wait, deliberately. A cron job must not hang because the
        monitoring server is down — the events stay in the buffer and the next
        invocation delivers them.
        """
        self._flushing.set()

        if not self._thread.is_alive():
            return

        self._thread.join(timeout)

        if self._thread.is_alive():
            # Leaving it running is safe here in a way it was not in Node: the
            # thread is a daemon inside a bounded request, and the interpreter
            # will not wait for it.
            self._reporter.flush_timeout(timeout)

    def _run(self) -> None:
        while True:
            draining = self._flushing.is_set()

            try:
                claimed = self._buffer.claim(MAX_BATCH_EVENTS)
            except RaqeebahError as e:
                self._reporter.buffer_failed(str(e))
                self._stopped.set()
                return

            if not claimed:
                if draining:
                    return
                # Idle is the moment for maintenance: nothing of ours is in
                # flight for the sweep to take back, and against an empty buffer
                # it is two cheap statements.
                self._maintain()
                time.sleep(_FLUSH_INTERVAL)
                continue

            try:
                self._deliver(claimed.ids, claimed.payloads)
                self._episode.recovered()
                self._attempt_count = 0
            except SendError as e:
                self._release(claimed.ids)

                if e.kind == "fatal":
                    self._reporter.fatal(e.server_error or ServerError(0, "", str(e)))
                    self._stopped.set()
                    return

                self._episode.failing(
                    Trouble.THROTTLED if e.kind == "throttled" else Trouble.UNREACHABLE,
                    str(e),
                )
                self._backoff(e.retry_after)
            except RaqeebahError as e:
                self._reporter.buffer_failed(str(e))
                self._stopped.set()
                return

    def _deliver(self, ids: list[int], payloads: list[str]) -> None:
        """Send one batch, isolating a malformed event if the server refuses the
        whole thing because of one of them."""
        take = pack(
            [len(p.encode("utf-8")) for p in payloads],
            MAX_BATCH_EVENTS,
            MAX_BATCH_BYTES,
        )

        # Anything the byte ceiling excluded goes straight back, unattempted.
        if take < len(ids):
            self._release(ids[take:])

        bisect(self, ids[:take], payloads[:take])

    def attempt(self, ids: list[int], payloads: list[str]) -> AttemptResult:
        try:
            self._transport.post_signed(
                _BATCH_PATH, self._credential, batch_body(payloads)
            )
        except ServerError as e:
            disposition = classify(e.status, e.code)
            if disposition == "fatal":
                return AttemptResult(Attempt.FATAL, e, str(e))
            if disposition == "malformed":
                return AttemptResult(Attempt.MALFORMED, e, str(e))
            return AttemptResult(
                Attempt.TRANSIENT, None, str(e), retry_after=e.retry_after
            )
        except RaqeebahError as e:
            # A transport failure: no response, so no hint.
            return AttemptResult(Attempt.TRANSIENT, None, str(e))

        # Every event in a 2xx is delivered, including those the server reported
        # as `inserted: false` — that flag means it already had the event, which
        # is success. Reading it as a failure would resend the same batch forever.
        self._quietly(lambda: self._buffer.ack(ids))
        return AttemptResult(Attempt.DELIVERED)

    def discard(self, event_id: int, error: ServerError) -> None:
        """Drop a single event the server will never accept.

        Loud, and recorded. The running total is kept in the buffer so a reader
        later sees that lines are missing rather than inferring a quiet gap.
        """

        def drop() -> None:
            self._buffer.ack([event_id])
            self._buffer.add_dropped(1)

        self._quietly(drop)
        self._reporter.discarded(error)

    def _release(self, ids: list[int]) -> None:
        self._quietly(lambda: self._buffer.nack(ids))

    def _maintain(self) -> None:
        """Reclaim rows a dead holder left claimed, and trim to the bounds.

        Failures here are swallowed on purpose. This is housekeeping on an idle
        sender, and a buffer that has genuinely broken will say so through the
        next ``claim``, which is where the sender stops. Turning a failed sweep
        into that same stop would take a working sender down for a maintenance
        pass it did not need.
        """
        now = time.monotonic()
        if (
            self._last_maintenance is not None
            and now - self._last_maintenance < _MAINTENANCE_INTERVAL
        ):
            return
        self._last_maintenance = now

        evicted = 0
        with contextlib.suppress(RaqeebahError):
            self._buffer.sweep_expired()
            evicted = self._buffer.evict()

        if evicted > 0:
            self._reporter.evicted(evicted)

    def _backoff(self, retry_after: int | None = None) -> None:
        """Wait before the next attempt.

        A flush must not sit out a full minute of backoff — the caller's own
        timeout decides how long to keep trying — but it must still wait.
        Returning immediately here turns the drain into a spin: against a refused
        connection, which fails instantly, that burns the whole flush window
        doing nothing.
        """
        delay = wait_for(self._attempt_count, retry_after)

        # Only the guess escalates. When the server has named a time, growing the
        # exponent on top of it would answer a later refusal with a minute's wait
        # after being asked for a second — overriding the thing this reads the
        # header to respect.
        if retry_after is None:
            self._attempt_count += 1

        deadline = time.monotonic() + delay

        while True:
            now = time.monotonic()
            if now >= deadline:
                return
            remaining = deadline - now

            if self._flushing.is_set() and remaining > _DRAIN_BACKOFF:
                time.sleep(_DRAIN_BACKOFF)
                return

            time.sleep(min(remaining, _FLUSH_INTERVAL))

    @staticmethod
    def _quietly(work: Callable[[], None]) -> None:
        """Buffer trouble on the acknowledgement paths is swallowed, as it is in
        Rust. The alternative is worse: the batch has already been delivered, and
        turning a failed ``DELETE`` into a send failure would resend every event
        in it. The next ``claim`` is where a broken buffer stops the sender."""
        with contextlib.suppress(RaqeebahError):
            work()
