"""Fixtures that make sure a test closes what it opened.

``filterwarnings = ["error"]`` in ``pyproject.toml`` turns Python 3.12+'s
``ResourceWarning: unclosed database`` into a failure, which is the behaviour
worth having: an SDK that leaks a SQLite connection per client would leak one in
an application too, and the warning is the only thing that would ever say so.
"""

from collections.abc import Iterator

import pytest

from raqeebah._buffer import EventBuffer
from raqeebah._client import Raqeebah


@pytest.fixture
def buffer() -> Iterator[EventBuffer]:
    b = EventBuffer.in_memory()
    try:
        yield b
    finally:
        b.close()


@pytest.fixture
def raqeebah() -> Iterator[Raqeebah]:
    """A client with an in-memory buffer and no sender, torn down afterwards.

    Nothing drains it, so a test can read back exactly what was recorded — which
    is the thing worth asserting.
    """
    client = Raqeebah._for_test()
    try:
        yield client
    finally:
        client._teardown()
