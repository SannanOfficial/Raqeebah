"""What can go wrong, and how the sender should treat a server response."""

from __future__ import annotations

from typing import Literal


class RaqeebahError(Exception):
    """Base of everything this package raises.

    Deliberately shallow. Delivery problems — an unreachable server, a throttled
    service, a rejected event — are *not* raised at all: they happen on the
    sender thread long after the call that produced the event returned, and they
    go to a :class:`~raqeebah.Reporter`. What subclasses this is the narrow set
    of things that can go wrong at the moment you ask.

    Rust has one more, ``Error::Disconnected``, for a worker thread that died.
    There is no worker here at all — a producer commits on its own thread — so
    there is no such failure, and an exception nobody can ever catch would be
    worse than its absence.
    """


class ConfigError(RaqeebahError):
    """The credentials or server URL are wrong on their face, or the server
    refused them at ``connect``."""


class BufferFailure(RaqeebahError):
    """The event could not be written to, or read from, the buffer.

    Named ``BufferFailure`` rather than ``BufferError`` because that name is
    already a builtin, and shadowing a builtin exception in a library someone
    else imports is a trap for the reader rather than a convenience.
    """


class TransportError(RaqeebahError):
    """``connect`` could not reach the server to verify the credentials."""


class FlushTimeout(RaqeebahError):
    """A flush ran out of time with events still buffered.

    They are still on disk (unless buffering is in memory) and go out at the
    next start.
    """

    def __init__(self, pending: int) -> None:
        super().__init__(f"the flush timed out with {pending} event(s) still buffered")
        self.pending = pending


class ServerError(RaqeebahError):
    """The server's error envelope: ``{"error": "<code>", "message": "<text>"}``.

    ``code`` is kept as a plain string rather than an enum. An unrecognised code
    from a newer server should classify as retryable and be reported verbatim,
    not fail to parse.
    """

    def __init__(
        self,
        status: int,
        code: str,
        message: str,
        retry_after: int | None = None,
    ) -> None:
        # `{code} ({status}): {message}` — the same rendering as Rust's
        # `Display`, which the sender relies on to tell a throttle from an
        # outage.
        super().__init__(f"{code} ({status}): {message}")
        self.status = status
        self.code = code
        self.detail = message
        #: What the server's ``Retry-After`` asked for, in whole seconds. Only a
        #: ``429`` carries one, so this is ``None`` everywhere else — including
        #: on a transport failure, which has no response to read a header from.
        self.retry_after = retry_after


Disposition = Literal["retry", "fatal", "malformed"]
"""How the sender should treat a server response.

``retry``
    Try again later. The events stay in the buffer.
``fatal``
    Stop sending. Retrying cannot help, and the credential needs a human.
``malformed``
    The server refused this batch's *content*. Retrying it unchanged would fail
    identically and block everything behind it, so it gets bisected down to the
    offending event.
"""

_FATAL_CODES = frozenset(
    {
        # A credential problem. No amount of waiting fixes a wrong key, and
        # retrying a rejected signature just burns the buffer's lifetime.
        "invalid_api_key",
        "bad_signature",
        "service_revoked",
        "unauthenticated",
        "forbidden",
        "not_found",
    }
)


def classify(status: int, code: str) -> Disposition:
    """Decide what to do about a response.

    The three wrong answers this exists to prevent: retrying a bad signature
    forever, dropping events because the database was briefly down, and letting
    one malformed event wedge the queue permanently.
    """
    if code in _FATAL_CODES:
        return "fatal"

    # `stale_timestamp` is the clock, not the credential. Worth one re-signed
    # attempt — and worth continuing after that, because NTP may well fix it
    # while the events sit in the buffer.
    #
    # `rate_limited` means "too fast", not "wrong": the server meters ingestion
    # per service. Retrying is what keeps a throttled sender lossless — and the
    # response carries a `Retry-After` saying exactly how long, which the sender
    # reads from `ServerError.retry_after` and waits out rather than guessing.
    if code in ("stale_timestamp", "rate_limited"):
        return "retry"

    if code == "bad_request":
        return "malformed"

    # 5xx, and anything unparseable or unfamiliar. A proxy error page reads like
    # the latter, and those are transient.
    del status
    return "retry"
