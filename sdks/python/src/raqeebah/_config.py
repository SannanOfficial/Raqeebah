"""What the SDK needs to send as one service, and where its diagnostics go."""

from __future__ import annotations

import logging
import os
import uuid
from dataclasses import dataclass, field
from pathlib import Path

from ._errors import ServerError
from ._sender import Reporter, Trouble

_logger = logging.getLogger("raqeebah")


@dataclass(frozen=True)
class Buffering:
    """Where events wait between being recorded and being accepted by the server.

    Both forms are named constructors rather than one optional argument, so
    in-memory is a choice someone makes rather than a default they stumble into.
    """

    directory: Path | None

    @staticmethod
    def durable(directory: str | os.PathLike[str]) -> Buffering:
        """A directory the SDK owns.

        It writes ``{service_id}.db`` inside it, and an outage or a crash delays
        delivery rather than losing it — the guarantee the whole design exists
        for. The file is the same format the Rust and Node SDKs write.
        """
        return Buffering(Path(directory))

    @staticmethod
    def in_memory() -> Buffering:
        """No file on disk.

        **Unsent events die with the process.** Anything not yet accepted by the
        server when the process ends is gone: not delayed, gone. That includes
        everything produced during an outage, and everything still in flight at a
        crash.

        This is here because an application may genuinely not be allowed to write
        beside itself — a read-only container, a function runtime. It is not the
        default, and it should not be chosen to avoid thinking about where the
        file goes.
        """
        return Buffering(None)

    @property
    def is_durable(self) -> bool:
        return self.directory is not None


@dataclass
class Config:
    """Everything the SDK needs to send as one service.

    Passed in, never read from a file. An application already has its own
    configuration story — environment, a secrets manager, its own config file —
    and an SDK that went looking for ``~/.config/raqeebah/config.toml`` would be
    competing with it. The CLI reads that file because the CLI is what writes it.
    """

    #: Base URL of the Raqeebah server, e.g. ``https://logs.internal:3000``.
    server: str
    #: From the dashboard, when the service was registered.
    service_id: str | uuid.UUID
    #: The ``rqb_…`` key shown once at registration.
    api_key: str
    #: Where unsent events wait. See :class:`Buffering`.
    buffer: Buffering = field(default_factory=lambda: Buffering.durable(".raqeebah"))
    #: Where delivery problems are reported. Defaults to :class:`DefaultReporter`.
    reporter: Reporter | None = None


class DefaultReporter:
    """The reporter used when the caller supplies none.

    Delivery problems go through the standard library's ``logging`` at
    ``warning`` and ``error``, on the ``raqeebah`` logger. That is the same
    choice Rust's default makes with ``tracing``: the ambient facade an
    application's other operational messages already travel through.

    It is also why :class:`~raqeebah.logging.RaqeebahHandler` refuses records
    from this logger. Without that, a server being unreachable would produce a
    warning, the handler would turn the warning into an event, and the event
    would be queued for the server that is unreachable.
    """

    def buffer_failed(self, message: str) -> None:
        _logger.error(
            "the event buffer failed (%s); nothing further will be recorded.", message
        )

    def discarded(self, error: ServerError) -> None:
        _logger.warning("the server rejected one event and it was dropped: %s", error)

    def evicted(self, count: int) -> None:
        _logger.warning(
            "%d buffered event(s) were too old or too many to keep, "
            "and were discarded.",
            count,
        )

    def failing(self, trouble: Trouble, message: str) -> None:
        if trouble is Trouble.THROTTLED:
            _logger.warning(
                "the server is rate limiting this service (%s); events are being "
                "buffered and will be delivered as it allows.",
                message,
            )
        else:
            _logger.warning(
                "cannot reach the server (%s); events are being buffered.", message
            )

    def recovered(self) -> None:
        _logger.warning("buffered events are being delivered again.")

    def fatal(self, error: ServerError) -> None:
        _logger.error(
            "the server rejected this service's credentials (%s). Nothing further "
            "will be sent, and the buffered events are kept.",
            error,
        )

    def flush_timeout(self, timeout: float) -> None:
        _logger.warning(
            "%gs flush timeout reached; unsent events stay buffered.", timeout
        )
