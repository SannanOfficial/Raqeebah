"""Capturing an application's existing ``logging`` output.

Attached once at startup, after which every record through that logger is sent to
Raqeebah as well as wherever it already went. There is nothing else to change: no
call sites, no wrappers.

::

    import logging
    from raqeebah.logging import RaqeebahHandler

    logging.getLogger().addHandler(RaqeebahHandler(raqeebah))

This is a handler, so it composes beside the application's own rather than
replacing it — the same shape as Rust's ``tracing`` layer, and unlike Rust's
``log`` hook, which has to capture *without* printing because ``log`` permits
exactly one logger per process.

Records attach to the ambient run — the one created at ``connect`` — because a
handler is installed once for the process and has no run of its own.

This module is named ``logging`` and shadows nothing: Python 3 imports are
absolute, so ``import logging`` inside this package still finds the standard
library.
"""

from __future__ import annotations

import logging

from ._client import Raqeebah
from ._event import Metadata

_RESERVED = frozenset(
    {
        # Everything `logging.LogRecord.__init__` sets. What is left after
        # removing these is what the caller passed as `extra`, which is the part
        # worth keeping as metadata.
        "args",
        "created",
        "exc_info",
        "exc_text",
        "filename",
        "funcName",
        "levelname",
        "levelno",
        "lineno",
        "module",
        "msecs",
        "message",
        "msg",
        "name",
        "pathname",
        "process",
        "processName",
        "relativeCreated",
        "stack_info",
        "taskName",
        "thread",
        "threadName",
    }
)

_OWN_LOGGER = "raqeebah"


class RaqeebahHandler(logging.Handler):
    """A ``logging.Handler`` that records every record against the ambient run."""

    def __init__(self, raqeebah: Raqeebah, level: int = logging.NOTSET) -> None:
        super().__init__(level)
        self._raqeebah = raqeebah

    def emit(self, record: logging.LogRecord) -> None:
        if self._is_our_own(record):
            return

        try:
            message = record.getMessage()
            if record.exc_info:
                # The traceback goes in the message rather than in metadata, so
                # an ordinary message search finds the failure it describes.
                message = f"{message}\n{self.format_exception(record)}"

            self._raqeebah.log_with(message, _fields(record))
        except Exception:
            # `handleError` is logging's own contract for this: by default it
            # prints to stderr when `logging.raiseExceptions` is on and stays
            # silent otherwise. A monitoring handler must never be the reason an
            # application's own logging call raises.
            self.handleError(record)

    def format_exception(self, record: logging.LogRecord) -> str:
        formatter = self.formatter or logging.Formatter()
        return formatter.formatException(record.exc_info)  # type: ignore[arg-type]

    @staticmethod
    def _is_our_own(record: logging.LogRecord) -> bool:
        """Records from the ``raqeebah`` logger are dropped, and this is
        load-bearing rather than tidiness.

        ``DefaultReporter`` reports delivery trouble through this same facade. So
        a server that is down produces a warning, this handler would turn the
        warning into an event, and the event would be queued for the server that
        is down — each failed attempt producing another. Rust and Node carry that
        warning in their documentation because their reporter and their hook use
        different channels. Here they use the same one, so the loop is closed in
        code instead.
        """
        return record.name == _OWN_LOGGER or record.name.startswith(_OWN_LOGGER + ".")


def _fields(record: logging.LogRecord) -> Metadata:
    """The record's own fields, plus whatever the caller passed as ``extra``.

    ``level`` and ``logger`` are named to match what the other two SDKs store, so
    a dashboard filter written against one works against all three.
    """
    fields: Metadata = {
        "level": record.levelname.lower(),
        "logger": record.name,
        "module": record.module,
        "line": record.lineno,
    }
    if record.funcName:
        fields["function"] = record.funcName

    for key, value in record.__dict__.items():
        if key not in _RESERVED and not key.startswith("_"):
            fields[key] = value

    return fields
