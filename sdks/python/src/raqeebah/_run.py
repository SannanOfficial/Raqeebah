"""One execution, from ``init`` to its terminal event."""

from __future__ import annotations

import itertools
import threading
import uuid

from ._buffer import EventBuffer
from ._event import (
    FAILURE,
    LOG,
    SUCCESS,
    Event,
    Metadata,
    lifecycle_event,
    message_event,
)

NAMESPACE = "sdk"
"""This front end's idempotency namespace. See ``idempotency_key`` in
``_event.py`` for why it exists.

``sdk``, the same as the Rust and Node SDKs, and not a namespace of its own. The
namespace guards a key space that two front ends can share inside one process —
the CLI adopting an SDK's ``run_id``, or the reverse. Two SDKs never share a
``run_id``, because each generates its own UUID and the uniqueness constraint is
scoped by run. Which SDK produced an event is recorded where it belongs: the
``sdk`` field of the init event's metadata.
"""


class RunState:
    """The identity and event numbering of one run."""

    def __init__(self) -> None:
        # The id is a UUID and must stay one: `one_lifecycle_event_per_run` in
        # the schema is keyed on `run_id` alone and is *not* scoped by
        # `service_id`, so two services choosing the same readable name at the
        # same instant would silently see each other's lifecycle events
        # deduplicated away.
        self.run_id = str(uuid.uuid4())
        # `itertools.count` hands out each value exactly once across threads,
        # which a `+= 1` on an int would not.
        self._sequence = itertools.count()

    def lifecycle(self, status: str, metadata: Metadata | None) -> Event:
        return lifecycle_event(
            NAMESPACE, self.run_id, next(self._sequence), status, metadata
        )

    def message(self, status: str, message: str, metadata: Metadata | None) -> Event:
        return message_event(
            NAMESPACE, self.run_id, next(self._sequence), status, message, metadata
        )


class Run:
    """One execution, from ``init`` to its terminal event.

    Letting a ``Run`` go out of scope without calling :meth:`success` or
    :meth:`failure` leaves it open, and open is a legitimate state — the server's
    rollup reports such a run as ``open`` rather than guessing. What it must not
    do is report a made-up outcome.
    """

    def __init__(self, state: RunState, buffer: EventBuffer) -> None:
        self._state = state
        self._buffer = buffer
        self._finished = False
        self._lock = threading.Lock()

    @property
    def id(self) -> str:
        """The run id, as it appears in the dashboard."""
        return self._state.run_id

    def log(self, message: str) -> None:
        """Record a line against this run."""
        self.log_with(message, None)

    def log_with(self, message: str, metadata: Metadata | None) -> None:
        """Record a line with structured metadata beside it."""
        self._buffer.enqueue_all([self._state.message(LOG, message, metadata)])

    def success(self) -> None:
        """End the run as a success.

        An SDK may assert this outright, unlike the CLI: it knows what it was
        measuring, where a wrapper only knows an exit code.
        """
        self._finish(SUCCESS, None, None)

    def failure(self, reason: str) -> None:
        """End the run as a failure, with a reason a reader can act on."""
        self._finish(FAILURE, reason, None)

    def failure_with(self, reason: str, metadata: Metadata | None) -> None:
        """End the run as a failure, carrying metadata as well as a reason."""
        self._finish(FAILURE, reason, metadata)

    def _finish(
        self, status: str, reason: str | None, metadata: Metadata | None
    ) -> None:
        # Rust's `success` and `failure` consume the run, so ending one twice
        # does not compile. Python has no move semantics, so the same guarantee
        # is a check: the server's `one_lifecycle_event_per_run` index would
        # refuse a second terminal event anyway, and buffering one that can never
        # be accepted is a bisection nobody needs.
        with self._lock:
            if self._finished:
                return
            self._finished = True

        # The reason goes in `message` rather than metadata so it is reachable by
        # ordinary message search, which is where someone looking for a failure
        # will start.
        event = (
            self._state.lifecycle(status, metadata)
            if reason is None
            else self._state.message(status, reason, metadata)
        )
        self._buffer.enqueue_all([event])
