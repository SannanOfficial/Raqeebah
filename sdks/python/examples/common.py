"""Shared setup for the examples.

Deliberately not a config file: an application already has its own way of holding
secrets, and these examples should not suggest that Raqeebah wants to own that.
Environment variables are the smallest thing that shows the shape without
proposing a pattern.
"""

from __future__ import annotations

import os
import sys

from raqeebah import Buffering, Config


def config(buffer: Buffering | None = None) -> Config:
    """The three things the SDK has no default for, read from the environment."""
    settings = Config(
        server=required(
            "RAQEEBAH_SERVER",
            "the base URL of your server, e.g. https://logs.internal:3000",
        ),
        service_id=required(
            "RAQEEBAH_SERVICE_ID",
            "the service id shown beside the key in the dashboard",
        ),
        api_key=required(
            "RAQEEBAH_API_KEY",
            "the rqb_… key shown once when the service was registered",
        ),
    )
    if buffer is not None:
        settings.buffer = buffer
    return settings


def required(name: str, what: str) -> str:
    """Exits rather than raising: a missing variable is the reader's setup, not a
    bug in the example, and a traceback would bury the one line that helps."""
    value = os.environ.get(name)
    if not value or not value.strip():
        print(f"set {name} — {what}", file=sys.stderr)
        raise SystemExit(2)
    return value
