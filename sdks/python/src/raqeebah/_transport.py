"""Signed HTTP to the Raqeebah server.

A port of ``crates/core/src/transport.rs``. Built on ``http.client`` rather than
``urllib.request`` for one reason: the connection is kept alive between batches.
``urllib`` opens a fresh TCP and TLS handshake per request, and a busy sender
makes ten requests a second — the same reason ``ureq``'s agent pools on the Rust
side.
"""

from __future__ import annotations

import contextlib
import http.client
import json
import ssl
import threading
import time
from dataclasses import dataclass
from urllib.parse import urlsplit

from ._errors import ServerError, TransportError
from ._signing import (
    HEADER_SERVICE_ID,
    HEADER_SIGNATURE,
    HEADER_TIMESTAMP,
    sign,
)

TOTAL_TIMEOUT_SECONDS = 30.0
"""Bounds the gap between signing a request and the server reading its timestamp
header. The server accepts 60 seconds of lag, so a request that took longer than
this would start failing as ``stale_timestamp`` rather than as the timeout it
actually is."""


@dataclass(frozen=True)
class Credential:
    service_id: str
    hmac_key: str


class Transport:
    def __init__(self, base_url: str) -> None:
        parts = urlsplit(base_url if "://" in base_url else f"https://{base_url}")
        if not parts.hostname:
            raise TransportError(f"{base_url!r} is not a URL with a host in it")

        self._https = parts.scheme != "http"
        self._host = parts.hostname
        self._port = parts.port
        # The trailing slash goes, or every path would be posted to `//events/batch`.
        self._prefix = parts.path.rstrip("/")

        self._lock = threading.Lock()
        self._connection: http.client.HTTPConnection | None = None

    @property
    def base_url(self) -> str:
        scheme = "https" if self._https else "http"
        host = f"{self._host}:{self._port}" if self._port else self._host
        return f"{scheme}://{host}{self._prefix}"

    def post_signed(
        self,
        path: str,
        credential: Credential,
        body: bytes,
        timestamp: int | None = None,
    ) -> object:
        """Send a signed request and return the parsed response.

        The body is signed and sent as the same bytes. Serialising once and
        passing them through is not a micro-optimisation — re-serialising between
        the two would sign one document and send another, and every request would
        come back ``bad_signature``.

        The timestamp is taken here, on every call including retries, because a
        signature is only valid inside the server's 60-second window.
        """
        stamp = int(time.time()) if timestamp is None else timestamp
        headers = {
            HEADER_SERVICE_ID: credential.service_id,
            HEADER_TIMESTAMP: str(stamp),
            HEADER_SIGNATURE: sign(credential.hmac_key, stamp, body),
            "content-type": "application/json",
            "content-length": str(len(body)),
        }

        status, text, retry_after = self._request(
            f"{self._prefix}{path}", headers, body
        )

        if 200 <= status < 300:
            try:
                return json.loads(text)
            except ValueError as e:
                raise TransportError(
                    f"could not parse the server's response: {e}"
                ) from e

        raise parse_error(status, text, retry_after)

    def _request(
        self, path: str, headers: dict[str, str], body: bytes
    ) -> tuple[int, str, int | None]:
        """One request on the kept-alive connection, retried once on a stale one.

        A pooled connection the server has since closed fails on the *send*, not
        on anything the caller did. Reconnecting and trying once more is the
        difference between keep-alive being an optimisation and it being a source
        of spurious delivery failures.
        """
        with self._lock:
            for attempt in (0, 1):
                connection = self._connect()
                try:
                    connection.request("POST", path, body=body, headers=headers)
                    response = connection.getresponse()
                    # Read before the body, because the body read is what has to
                    # happen on every path: an unread response poisons the
                    # kept-alive connection for the next request.
                    retry_after = parse_retry_after(response.getheader("retry-after"))
                    text = response.read().decode("utf-8", errors="replace")
                    return response.status, text, retry_after
                except (
                    http.client.HTTPException,
                    OSError,
                ) as e:
                    self._discard()
                    if attempt == 0 and _is_stale_connection(e):
                        continue
                    raise TransportError(_describe(e)) from e

        raise AssertionError("unreachable")

    def _connect(self) -> http.client.HTTPConnection:
        if self._connection is not None:
            return self._connection

        if self._https:
            self._connection = http.client.HTTPSConnection(
                self._host,
                self._port,
                timeout=TOTAL_TIMEOUT_SECONDS,
                context=ssl.create_default_context(),
            )
        else:
            self._connection = http.client.HTTPConnection(
                self._host, self._port, timeout=TOTAL_TIMEOUT_SECONDS
            )
        return self._connection

    def _discard(self) -> None:
        if self._connection is not None:
            # A socket already broken can fail to close in any way it likes, and
            # none of them are worth reporting: the connection is being thrown
            # away either way.
            with contextlib.suppress(Exception):
                self._connection.close()
            self._connection = None

    def close(self) -> None:
        """Close the connection without waiting for a request in flight.

        Deliberately does **not** take the lock. This runs from ``atexit`` and
        from a shutdown that has already given up, and the lock is held for the
        whole of a request — so waiting for it would mean an application's exit
        blocking for the full 30-second socket timeout, which is exactly the
        bound ``shutdown`` exists to keep.

        Closing the socket from under the reader is the point rather than a
        hazard: the blocked request fails, the sender releases its batch
        unattempted, and the events stay buffered for the next start. Every
        outcome of the race is a connection that is gone, which is a state the
        rest of this class already handles.
        """
        connection, self._connection = self._connection, None
        if connection is not None:
            with contextlib.suppress(Exception):
                connection.close()


def _is_stale_connection(e: BaseException) -> bool:
    """Whether this failure looks like a pooled connection the server dropped.

    A timeout is *not* on this list. Retrying one immediately would double the
    wait the caller asked for, and a server slow enough to time out is a server
    the backoff should handle rather than the transport.
    """
    return isinstance(
        e,
        (
            http.client.RemoteDisconnected,
            http.client.BadStatusLine,
            http.client.CannotSendRequest,
            http.client.ImproperConnectionState,
            ConnectionResetError,
            BrokenPipeError,
        ),
    )


def parse_error(status: int, body: str, retry_after: int | None = None) -> ServerError:
    """Read the server's error envelope, falling back to something usable.

    Two shapes reach here. Handlers return ``{"error", "message"}`` JSON; axum's
    own extractor rejections — a malformed body, a missing content type — return
    plain text. A reverse proxy in front may return HTML. None of those should
    turn into a parse failure that hides the status code.
    """
    try:
        parsed = json.loads(body)
    except ValueError:
        parsed = None

    if (
        isinstance(parsed, dict)
        and isinstance(parsed.get("error"), str)
        and isinstance(parsed.get("message"), str)
    ):
        return ServerError(status, parsed["error"], parsed["message"], retry_after)

    return ServerError(status, "", summarise(body), retry_after)


def parse_retry_after(header: str | None) -> int | None:
    """Read ``Retry-After`` as whole seconds, and refuse to guess.

    HTTP also permits an absolute date. This server never sends one — it emits an
    integer clamped to ``[1, 60]`` — but a proxy in front might, and a date
    parsed wrongly would be worse than no hint at all, so anything that is not a
    plain non-negative integer is ignored and the sender falls back to its own
    backoff.

    The ceiling is the sender's own ``_MAX_BACKOFF``. Honouring an arbitrary
    value would let a broken or hostile intermediary park a sender for hours by
    answering with one large number.
    """
    max_retry_after_seconds = 60

    if header is None:
        return None
    # `int()` would accept "+5", "1_0" and a unicode digit; none of those is what
    # the header means.
    if not header.strip().isascii() or not header.strip().isdigit():
        return None

    return min(int(header.strip()), max_retry_after_seconds)


def summarise(body: str) -> str:
    """Keep an HTML error page from filling the terminal while still showing
    enough of it to recognise which proxy produced it."""
    trimmed = body.strip()
    if not trimmed:
        return "the server returned no explanation"
    if len(trimmed) <= 200:
        return trimmed
    return trimmed[:200] + "…"


def _describe(e: BaseException) -> str:
    """A socket failure's ``str()`` is often empty, which would make every
    network problem read identically — exactly what someone diagnosing one needs
    to tell apart."""
    text = str(e)
    return text if text else e.__class__.__name__
