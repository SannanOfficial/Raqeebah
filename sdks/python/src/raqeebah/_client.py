"""The connection to a Raqeebah server, for one service."""

from __future__ import annotations

import atexit
import contextlib
import inspect
import os
import time
from collections.abc import Callable
from typing import TypeVar

from ._buffer import EventBuffer
from ._config import Config, DefaultReporter
from ._credentials import normalise_service_id, validate_key_shape
from ._errors import ConfigError, FlushTimeout, RaqeebahError, ServerError
from ._event import INIT, LOG, Metadata
from ._run import Run, RunState
from ._sender import Reporter, Sender
from ._signing import hmac_key
from ._transport import Credential, Transport
from ._version import __version__

_WHOAMI_PATH = "/services/whoami"

_FLUSH_POLL = 0.025

T = TypeVar("T")


class Raqeebah:
    """A connection to a Raqeebah server, for one service.

    Share one across your application; every method is safe to call from any
    thread.

    **Call :meth:`flush` or :meth:`shutdown` before the process ends.** An
    ``atexit`` handler cannot drain — by the time it runs there is no time left
    to spend on the network — so without one of those, events recorded in the
    last moments wait for the next start (with durable buffering) or are lost (in
    memory). What the handler does instead is report that events are being
    abandoned, so the omission is visible rather than silent.
    """

    def __init__(
        self,
        buffer: EventBuffer,
        transport: Transport,
        reporter: Reporter,
        sender: Sender | None,
        ambient: RunState,
    ) -> None:
        self._buffer = buffer
        self._transport = transport
        self._reporter = reporter
        self._sender = sender
        self._ambient = ambient

        atexit.register(self._report_abandoned)

    @classmethod
    def connect(cls, config: Config) -> Raqeebah:
        """Open the buffer, verify the credentials with the server, and start the
        sender.

        The credential check is a real request — ``POST /services/whoami``, which
        reads one indexed row, writes nothing and is charged no rate-limit
        budget. It is here because the alternative is that a wrong key looks like
        success and only surfaces later as ``bad_signature`` on the sender
        thread, where the application never sees it.
        """
        validate_key_shape(config.api_key)
        service_id = normalise_service_id(config.service_id)

        reporter: Reporter = config.reporter or DefaultReporter()
        _check_reporter(reporter)
        buffering = config.buffer

        buffer = (
            EventBuffer.open(buffering.directory, service_id)
            if buffering.directory is not None
            else EventBuffer.in_memory()
        )

        # The same two calls the CLI makes the moment it opens the buffer, and
        # for the same reasons.
        #
        # The sweep reclaims rows a previous run claimed and died holding.
        # Without it those events are buffered, durable, and never sent again —
        # the one failure the durable buffer exists to prevent, arrived at by a
        # different road. It can cause a re-send, which is safe: the payload goes
        # back byte for byte, timestamp included, so the server recognises the
        # duplicate.
        #
        # The eviction drops rows already too old for the server's 90-day
        # window. They would be refused as `bad_request`, which is not retryable,
        # so each one is a poison pill at the head of the queue until it is gone.
        buffer.sweep_expired()
        evicted = buffer.evict()
        if evicted > 0:
            reporter.evicted(evicted)

        transport = Transport(config.server)
        credential = Credential(
            service_id=service_id, hmac_key=hmac_key(config.api_key)
        )

        try:
            # `{}` is the smallest body that parses, and there must be one
            # because the signature covers it.
            transport.post_signed(_WHOAMI_PATH, credential, b"{}")
        except ServerError as e:
            buffer.close()
            transport.close()
            # A server error at `connect` is a credential problem the caller has
            # to fix, not something to retry — the handshake is the only place a
            # server error is raised to the caller at all.
            raise ConfigError(str(e)) from e
        except BaseException:
            buffer.close()
            transport.close()
            raise

        sender = Sender(buffer, transport, credential, reporter)
        ambient = RunState()
        raqeebah = cls(buffer, transport, reporter, sender, ambient)

        # The ambient run gets an `init` and no terminal event. A process that is
        # still running has not succeeded or failed, and `open` is the honest
        # reading — see the server's outcome rollup.
        #
        # Recorded before the sender starts, so the first thing on the wire is
        # the run being announced rather than whatever was left over.
        try:
            buffer.enqueue_all(
                [
                    ambient.lifecycle(
                        INIT,
                        {"pid": os.getpid(), "sdk": "python", "version": __version__},
                    )
                ]
            )
        except BaseException:
            raqeebah._teardown()
            raise

        sender.start()
        return raqeebah

    @property
    def run_id(self) -> str:
        """The id of the ambient run — the one bare :meth:`log` calls and the
        logging handler attach to."""
        return self._ambient.run_id

    def log(self, message: str) -> None:
        """Record a line against the ambient run.

        Returns once the event is committed to the buffer, not once it reaches
        the server. Delivery happens on a background thread and its troubles go
        to the :class:`~raqeebah.Reporter`, because a logging call is the wrong
        place to learn that a monitoring server is down.
        """
        self.log_with(message, None)

    def log_with(self, message: str, metadata: Metadata | None) -> None:
        """Record a line with structured metadata beside it."""
        self._buffer.enqueue_all([self._ambient.message(LOG, message, metadata)])

    def event(
        self, status: str, message: str | None, metadata: Metadata | None
    ) -> None:
        """Record an arbitrary event against the ambient run.

        The escape hatch: anything the shaped methods do not cover. ``status``
        must be one the server accepts — ``init``, ``log``, ``success``,
        ``failure`` or ``finished`` — and anything else is rejected as
        ``bad_request`` and dropped.
        """
        event = (
            self._ambient.lifecycle(status, metadata)
            if message is None
            else self._ambient.message(status, message, metadata)
        )
        self._buffer.enqueue_all([event])

    def run(self, name: str) -> Run:
        """Start a run and announce it.

        ``name`` is carried in the init event's metadata. The server has no
        run-name column — a run is identified by its id — but metadata is
        searchable, so this is where a readable label belongs.
        """
        state = RunState()
        self._buffer.enqueue_all(
            [state.lifecycle(INIT, {"name": name, "sdk": "python"})]
        )
        return Run(state, self._buffer)

    def track(self, name: str) -> contextlib.AbstractContextManager[Run]:
        """Run a block or a function as a tracked run: ``init`` before,
        ``success`` or ``failure`` after.

        Two spellings of one thing, both of which end the run as Rust's ``track``
        does::

            @raqeebah.track("nightly-report")
            def generate_report(): ...

            with raqeebah.track("nightly-report") as run:
                run.log("gathering rows")

        The value passes through untouched and an exception is recorded and
        re-raised unchanged. Raqeebah is watching the work, not participating in
        it, so a recording failure never becomes the caller's failure — those
        problems go to the :class:`~raqeebah.Reporter`.

        Rust distinguishes a returned ``Err`` from a panic and tags the second
        ``{"panicked": true}``. Python has one failure channel, so both arrive
        here as an exception and are recorded the same way. There is no honest
        way to tell them apart, and inventing one would put a flag on events that
        had not earned it.
        """
        return _TrackedRun(self, name)

    def flush(self, timeout: float) -> None:
        """Wait for everything recorded so far to reach the server.

        Repeatable — the sender keeps running afterwards. Bounded by ``timeout``
        seconds, because a process must not hang on its way out because the
        monitoring server is down; what is still buffered stays buffered.

        Raises :class:`~raqeebah.FlushTimeout` if the buffer has not drained in
        time, carrying how much is left.
        """
        deadline = time.monotonic() + timeout

        while True:
            pending = self._buffer.pending()
            if pending == 0:
                return
            if time.monotonic() >= deadline:
                raise FlushTimeout(pending)
            time.sleep(_FLUSH_POLL)

    def shutdown(self, timeout: float) -> None:
        """Flush, then stop the sender.

        Calling it twice is harmless; the second call finds nothing left to stop.
        Bounded by roughly twice ``timeout``: that long for the buffer to drain,
        then that long again for the sender to stop.

        The buffer is deliberately left open — a ``log`` after ``shutdown`` still
        commits, and goes out on the next start, exactly as it does in Rust.
        """
        failure: BaseException | None = None
        try:
            self.flush(timeout)
        except RaqeebahError as e:
            failure = e

        sender, self._sender = self._sender, None
        if sender is not None:
            sender.flush_and_join(timeout)

        # Only once the sender has stopped, so nothing is released out from under
        # a request still in flight. Anything left claimed here is whatever the
        # flush ran out of time for, and leaving it claimed would make the next
        # start wait out the full two-minute lease before it could send events
        # that are free right now.
        with contextlib.suppress(RaqeebahError):
            self._buffer.release_all()

        if failure is not None:
            raise failure

    def _report_abandoned(self) -> None:
        """The last word on unsent events.

        ``atexit`` runs while the interpreter is on its way out, and a drain is a
        network wait — so this cannot flush, and deliberately does not try.
        Python *could* be made to, and ``logging.shutdown`` sets a precedent for
        expecting it, but then ``shutdown`` would be the documented contract in
        three SDKs and optional in one of them. So it does the only other useful
        thing: says that events are being abandoned, rather than letting them
        disappear quietly. This is Rust's ``Drop``, in the one place Python
        offers to put it.
        """
        if self._sender is None:
            # Already shut down cleanly.
            self._teardown()
            return

        try:
            pending = self._buffer.pending()
            if pending > 0:
                self._reporter.buffer_failed(
                    f"dropped with {pending} event(s) unsent — "
                    "call flush() or shutdown() before exit"
                )
        except Exception:
            pass

        self._teardown()

    def _teardown(self) -> None:
        """Release everything, and stop being on the exit hook.

        Unregistering matters as much as closing: ``atexit`` holds a strong
        reference, so a client that stayed registered after being torn down would
        never be collected — and would be asked again, on a buffer it had already
        closed, when the interpreter finally exits.
        """
        with contextlib.suppress(Exception):
            atexit.unregister(self._report_abandoned)

        self._sender = None
        self._buffer.close()
        self._transport.close()

    # -- test seams ---------------------------------------------------------

    @classmethod
    def _for_test(cls) -> Raqeebah:
        """A client with an in-memory buffer and no sender.

        No sender means nothing drains the buffer, so a test can read back
        exactly what was recorded — which is the thing worth asserting. The
        ambient ``init`` is emitted here as ``connect`` does it, so the shape of a
        session under test matches the real one. Rust puts this behind
        ``cfg(test)``; Python has no equivalent, so it is private.
        """
        buffer = EventBuffer.in_memory()
        ambient = RunState()
        raqeebah = cls(
            buffer, Transport("http://127.0.0.1:1"), DefaultReporter(), None, ambient
        )
        buffer.enqueue_all(
            [
                ambient.lifecycle(
                    INIT, {"pid": os.getpid(), "sdk": "python", "version": "test"}
                )
            ]
        )
        return raqeebah

    @property
    def _test_buffer(self) -> EventBuffer:
        return self._buffer


class _TrackedRun(contextlib.ContextDecorator):
    """``track``'s two spellings.

    ``ContextDecorator`` gives the ``with`` form and the ``@`` form from one
    object, and ``_recreate_cm`` is what makes the decorator form open a fresh
    run per call rather than reusing the first one — a bug that would otherwise
    only show on the second call.
    """

    def __init__(self, raqeebah: Raqeebah, name: str) -> None:
        self._raqeebah = raqeebah
        self._name = name
        self._run: Run | None = None

    def _recreate_cm(self) -> _TrackedRun:
        return _TrackedRun(self._raqeebah, self._name)

    def __call__(self, func: Callable[..., T]) -> Callable[..., T]:
        if inspect.iscoroutinefunction(func):
            raise TypeError(
                f"track() cannot wrap the coroutine function {func.__name__!r}: "
                "calling it returns a coroutine immediately, so the run would be "
                "recorded as a success before the work had started. Use "
                "`with raqeebah.track(...)` inside the coroutine instead."
            )
        return super().__call__(func)

    def __enter__(self) -> Run:
        # If the run cannot be started, the work still has to happen. Losing the
        # record is bad; refusing to do the job because of it is worse.
        try:
            self._run = self._raqeebah.run(self._name)
        except RaqeebahError:
            self._run = None
        return self._run if self._run is not None else _DetachedRun()

    def __exit__(self, exc_type: object, exc: BaseException | None, tb: object) -> bool:
        run, self._run = self._run, None
        if run is None:
            return False

        with contextlib.suppress(RaqeebahError):
            if exc is None:
                run.success()
            else:
                run.failure(_describe(exc))

        # False, so the exception carries on unchanged.
        return False


class _DetachedRun(Run):
    """What ``with`` yields when the run could not be started.

    A stand-in rather than ``None``, so ``with raqeebah.track(…) as run:`` never
    hands the caller something their next line cannot call a method on. Losing
    the record is already bad; turning it into an ``AttributeError`` inside the
    work would be worse.
    """

    def __init__(self) -> None:
        # Deliberately not `Run.__init__`: there is no buffer to write to, and
        # opening one just to throw the rows away would spend a SQLite
        # connection on events nobody will ever read.
        self._state = RunState()
        self._finished = True

    def log(self, message: str) -> None:
        pass

    def log_with(self, message: str, metadata: Metadata | None) -> None:
        pass

    def success(self) -> None:
        pass

    def failure(self, reason: str) -> None:
        pass

    def failure_with(self, reason: str, metadata: Metadata | None) -> None:
        pass


def _check_reporter(reporter: Reporter) -> None:
    """Refuse a reporter that is missing a callback, at ``connect``.

    ``Reporter`` is a Protocol with docstring-only bodies, so an object missing
    one of the methods type-checks fine and then raises ``AttributeError`` at the
    moment the sender tries to call it — deep inside a background thread, long
    after the mistake, and only if that particular thing ever goes wrong. Rust
    and Node catch the same mistake at compile time.

    So it is caught here instead, beside the API-key check and for the same
    reason: a credential or a callback that is wrong on its face should fail in
    front of you.
    """
    if isinstance(reporter, Reporter):
        return

    missing = sorted(
        name
        for name in Reporter.__protocol_attrs__
        if not callable(getattr(reporter, name, None))
    )
    raise ConfigError(
        f"the reporter {type(reporter).__name__} is missing "
        f"{', '.join(missing)}. A Reporter needs all of: "
        f"{', '.join(sorted(Reporter.__protocol_attrs__))}."
    )


def _describe(exc: BaseException) -> str:
    """What Rust's ``E: Display`` would have produced.

    The message, not the traceback: the traceback is evidence for a debugger,
    while this string is what someone searching the dashboard for a failure will
    match on. An exception with no message falls back to its type, which is still
    more use than an empty line.
    """
    text = str(exc)
    return text if text else type(exc).__name__
