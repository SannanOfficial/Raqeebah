import pytest

from raqeebah._errors import ServerError
from raqeebah._sender import (
    Attempt,
    AttemptResult,
    Episode,
    SendError,
    Trouble,
    bisect,
    delay_for,
    jitter,
    wait_for,
)

BASE_BACKOFF = 0.5
MAX_BACKOFF = 60.0


class Recording:
    """Counts what the sender reported, so the once-per-episode rule can be
    asserted rather than assumed."""

    def __init__(self) -> None:
        self.failing_count = 0
        self.recovered_count = 0

    def buffer_failed(self, message: str) -> None: ...
    def discarded(self, error: ServerError) -> None: ...
    def evicted(self, count: int) -> None: ...
    def fatal(self, error: ServerError) -> None: ...
    def flush_timeout(self, timeout: float) -> None: ...

    def failing(self, trouble: Trouble, message: str) -> None:
        self.failing_count += 1

    def recovered(self) -> None:
        self.recovered_count += 1


def test_backoff_grows_and_stops_growing() -> None:
    assert delay_for(0) == BASE_BACKOFF
    assert delay_for(1) == BASE_BACKOFF * 2
    assert delay_for(2) == BASE_BACKOFF * 4

    previous = 0.0
    for attempt in range(40):
        d = delay_for(attempt)
        assert d >= previous, "backoff must not shrink"
        assert d <= MAX_BACKOFF, "backoff must stay capped"
        previous = d

    # A large attempt count must saturate, not overflow into a huge float or
    # wrap round to a short delay.
    assert delay_for(2**30) == MAX_BACKOFF


def test_jitter_stays_within_the_delay() -> None:
    for attempt in range(8):
        delay = delay_for(attempt)
        for _ in range(50):
            assert 0.0 <= jitter(delay) <= delay
    assert jitter(0.0) == 0.0


def test_jitter_is_not_constant() -> None:
    """Over many draws it must actually spread, or it is not doing the one job it
    exists for."""
    first = jitter(10.0)
    assert any(jitter(10.0) != first for _ in range(100))


def test_trouble_is_reported_once_per_episode_not_once_per_attempt() -> None:
    recording = Recording()
    episode = Episode(recording, quiet=5.0)

    for _ in range(10):
        episode.failing(Trouble.UNREACHABLE, "connection refused")
    assert recording.failing_count == 1

    # Recovery is held back until the trouble has been quiet for a while, which
    # is what stops a throttled sender alternating refusal and success from
    # announcing itself many times a second.
    episode.recovered()
    assert recording.recovered_count == 0

    # A zero-length quiet period stands in for time having passed.
    impatient = Episode(recording, quiet=0.0)
    impatient.failing(Trouble.THROTTLED, "slow down")
    impatient.recovered()
    assert recording.recovered_count == 1

    # And a second call with nothing having gone wrong says nothing.
    impatient.recovered()
    assert recording.recovered_count == 1


class FakeServer:
    """A server that rejects any batch containing ``poison``, exactly as the real
    one does for an event it cannot accept."""

    def __init__(self, poison: list[int]) -> None:
        self._poison = poison
        self.delivered: list[int] = []
        self.discarded: list[int] = []
        self.requests = 0

    def attempt(self, ids: list[int], payloads: list[str]) -> AttemptResult:
        self.requests += 1
        if any(i in self._poison for i in ids):
            error = ServerError(400, "bad_request", "message exceeds 1048576 bytes")
            return AttemptResult(Attempt.MALFORMED, error, str(error))
        self.delivered.extend(ids)
        return AttemptResult(Attempt.DELIVERED)

    def discard(self, event_id: int, error: ServerError) -> None:
        self.discarded.append(event_id)


def payloads(n: int) -> list[str]:
    return [f'{{"n":{i}}}' for i in range(n)]


def test_bisection_drops_only_the_offending_event() -> None:
    """The whole point: one unacceptable event costs exactly itself, and every
    other event in the batch is still delivered."""
    ids = list(range(16))
    sink = FakeServer([7])

    bisect(sink, ids, payloads(16))

    assert sink.discarded == [7]
    assert sorted(sink.delivered) == [i for i in ids if i != 7]


def test_bisection_handles_several_offenders_and_a_wholly_bad_batch() -> None:
    sink = FakeServer([0, 5, 6])
    bisect(sink, list(range(8)), payloads(8))
    assert sorted(sink.discarded) == [0, 5, 6]

    all_bad = FakeServer([0, 1, 2, 3])
    bisect(all_bad, [0, 1, 2, 3], payloads(4))
    assert len(all_bad.discarded) == 4
    assert all_bad.delivered == []


def test_bisection_costs_about_log2_extra_requests() -> None:
    """The cost has to stay logarithmic. A linear retry per event would turn a
    hundred-event batch into a hundred requests every time one is bad."""
    sink = FakeServer([100])
    bisect(sink, list(range(128)), payloads(128))
    assert sink.requests <= 20, f"{sink.requests} requests for one bad event in 128"


def test_a_clean_batch_costs_one_request() -> None:
    """The bisection is a recovery path, not part of the ordinary send."""
    sink = FakeServer([])
    bisect(sink, list(range(64)), payloads(64))
    assert sink.requests == 1
    assert len(sink.delivered) == 64


def test_a_fatal_response_stops_without_discarding_anything() -> None:
    """A credential failure must abort immediately rather than bisecting: the
    events are fine, and halving the batch would just repeat the rejection on
    smaller and smaller slices."""

    class Revoked:
        def attempt(self, ids: list[int], payloads: list[str]) -> AttemptResult:
            error = ServerError(403, "service_revoked", "service is revoked")
            return AttemptResult(Attempt.FATAL, error, str(error))

        def discard(self, event_id: int, error: ServerError) -> None:
            raise AssertionError("a revoked credential must not cost any events")

    with pytest.raises(SendError) as caught:
        bisect(Revoked(), [1, 2, 3], payloads(3))
    assert caught.value.kind == "fatal"


def test_a_throttle_is_distinguished_from_an_outage() -> None:
    """Both retry, but they read very differently to whoever is watching — so the
    bisection has to keep them apart on the way out."""

    class Answering:
        def __init__(self, message: str, retry_after: int | None = None) -> None:
            self._message = message
            self._retry_after = retry_after

        def attempt(self, ids: list[int], payloads: list[str]) -> AttemptResult:
            return AttemptResult(
                Attempt.TRANSIENT, None, self._message, retry_after=self._retry_after
            )

        def discard(self, event_id: int, error: ServerError) -> None:
            raise AssertionError("a transient failure must not cost any events")

    with pytest.raises(SendError) as throttled:
        bisect(Answering("rate_limited (429): slow down"), [1], payloads(1))
    assert throttled.value.kind == "throttled"

    with pytest.raises(SendError) as unreachable:
        bisect(Answering("connection refused"), [1], payloads(1))
    assert unreachable.value.kind == "transient"


def test_a_retry_after_is_honoured_as_a_floor() -> None:
    """The server's answer beats the guess.

    Without a hint the wait is drawn from ``[0, delay_for(attempt)]``, which on
    the first attempt averages a quarter of a second — far less than a server
    asking for five. Honouring the header is what stops a throttled sender
    returning before the bucket has refilled.
    """
    for _ in range(50):
        waited = wait_for(0, 5)
        assert waited >= 5.0, f"waited {waited}s, less than the server asked for"
        # And not much more: it is the server's figure plus a spread, not a
        # figure of our own.
        assert waited <= 5.0 + BASE_BACKOFF


def test_a_retry_after_still_spreads_a_fleet() -> None:
    """Two hosts told the same thing must not come back in the same instant,
    which is the whole reason the backoff is jittered at all."""
    first = wait_for(0, 2)
    assert any(wait_for(0, 2) != first for _ in range(100))


def test_without_a_hint_the_wait_is_the_old_backoff() -> None:
    for attempt in range(8):
        assert wait_for(attempt, None) <= delay_for(attempt)


def test_the_hint_rides_through_the_bisection() -> None:
    """It is read in the transport and spent in the backoff, with the whole
    bisection in between — so the thing worth asserting is that it survives the
    journey."""

    class Throttling:
        def attempt(self, ids: list[int], payloads: list[str]) -> AttemptResult:
            return AttemptResult(
                Attempt.TRANSIENT, None, "rate_limited (429): slow down", retry_after=4
            )

        def discard(self, event_id: int, error: ServerError) -> None:
            raise AssertionError("a throttle must not cost any events")

    with pytest.raises(SendError) as caught:
        bisect(Throttling(), [1], payloads(1))
    assert caught.value.kind == "throttled"
    assert caught.value.retry_after == 4
