import json
import logging
from collections.abc import Iterator
from typing import Any

import pytest

from raqeebah import Raqeebah
from raqeebah._config import DefaultReporter
from raqeebah.logging import RaqeebahHandler


def recorded(raqeebah: Raqeebah) -> list[dict[str, Any]]:
    return [json.loads(p) for p in raqeebah._test_buffer.claim(10_000).payloads]


@pytest.fixture
def attached(raqeebah: Raqeebah) -> Iterator[logging.Logger]:
    """A logger of this test's own, with the handler on it.

    Its own rather than the root logger: pytest installs handlers on the root,
    and a test that reconfigured it would change what every other test sees.
    """
    logger = logging.getLogger("test_app")
    logger.setLevel(logging.INFO)
    handler = RaqeebahHandler(raqeebah)
    logger.addHandler(handler)
    try:
        yield logger
    finally:
        logger.removeHandler(handler)


def test_the_handler_records_the_message_and_the_rest_as_metadata(
    raqeebah: Raqeebah, attached: logging.Logger
) -> None:
    attached.info("gathered yesterday's rows", extra={"rows": 18_204})
    attached.warning("the billing API is slow", extra={"retries": 3})
    attached.debug("below the level, and never arrives")

    captured = [e for e in recorded(raqeebah) if e["status"] == "log"]

    assert len(captured) == 2
    assert captured[0]["message"] == "gathered yesterday's rows"
    assert captured[0]["metadata"]["rows"] == 18_204
    assert captured[0]["metadata"]["level"] == "info"
    assert captured[0]["metadata"]["logger"] == "test_app"
    assert captured[1]["metadata"]["level"] == "warning"
    assert captured[1]["metadata"]["retries"] == 3


def test_the_handler_interpolates_the_message(
    raqeebah: Raqeebah, attached: logging.Logger
) -> None:
    """``logging``'s lazy ``%s`` formatting is the idiom, so the stored message
    has to be the rendered one rather than the template."""
    attached.info("the billing API took %dms", 2_400)

    assert recorded(raqeebah)[-1]["message"] == "the billing API took 2400ms"


def test_records_land_on_the_ambient_run(
    raqeebah: Raqeebah, attached: logging.Logger
) -> None:
    """A handler is installed once for the process and has no run of its own."""
    attached.info("one")

    assert all(e["run_id"] == raqeebah.run_id for e in recorded(raqeebah))


def test_a_traceback_is_appended_to_the_message(
    raqeebah: Raqeebah, attached: logging.Logger
) -> None:
    """In the message rather than in metadata, so an ordinary message search finds
    the failure it describes."""
    try:
        raise ValueError("the shard was locked")
    except ValueError:
        attached.exception("rebuilding the index failed")

    logged = recorded(raqeebah)[-1]
    assert logged["message"].startswith("rebuilding the index failed")
    assert "ValueError: the shard was locked" in logged["message"]
    assert "Traceback" in logged["message"]


def test_the_handler_carries_the_source_location(
    raqeebah: Raqeebah, attached: logging.Logger
) -> None:
    attached.info("where did this come from")

    metadata = recorded(raqeebah)[-1]["metadata"]
    assert metadata["module"] == "test_logging"
    assert metadata["function"] == "test_the_handler_carries_the_source_location"
    assert isinstance(metadata["line"], int)


def test_the_handler_drops_records_from_the_raqeebah_logger(
    raqeebah: Raqeebah,
) -> None:
    """This is load-bearing, not tidiness.

    ``DefaultReporter`` reports delivery trouble through this same facade. So a
    server that is down produces a warning, the handler would turn that warning
    into an event, and the event would be queued for the server that is down —
    each failed attempt producing another. Rust and Node carry that warning in
    their documentation because their reporter and their hook use different
    channels; here they use the same one, so the loop is closed in code.
    """
    own = logging.getLogger("raqeebah")
    child = logging.getLogger("raqeebah.sender")
    handler = RaqeebahHandler(raqeebah)
    own.addHandler(handler)
    child.addHandler(handler)
    own.setLevel(logging.INFO)
    child.setLevel(logging.INFO)

    try:
        own.warning("cannot reach the server")
        child.warning("cannot reach the server")
        # And the real path that produces those, not just a hand-written record.
        DefaultReporter().recovered()
    finally:
        own.removeHandler(handler)
        child.removeHandler(handler)

    assert [e["status"] for e in recorded(raqeebah)] == ["init"]


def test_an_unserialisable_extra_does_not_break_the_logging_call(
    raqeebah: Raqeebah, attached: logging.Logger
) -> None:
    """``extra=`` takes arbitrary objects. A monitoring handler must never be the
    reason an application's own logging call raises."""

    class Opaque:
        def __repr__(self) -> str:
            return "<opaque>"

    attached.info("with a strange field", extra={"thing": Opaque()})

    assert recorded(raqeebah)[-1]["metadata"]["thing"] == "<opaque>"


def test_the_handler_honours_its_own_level(raqeebah: Raqeebah) -> None:
    """Filtering stays ``logging``'s job, so this handler never disagrees with
    what the rest of the process thinks the level is."""
    logger = logging.getLogger("test_app_levels")
    logger.setLevel(logging.DEBUG)
    handler = RaqeebahHandler(raqeebah, level=logging.WARNING)
    logger.addHandler(handler)

    try:
        logger.info("below the handler's level")
        logger.warning("at it")
    finally:
        logger.removeHandler(handler)

    captured = [e for e in recorded(raqeebah) if e["status"] == "log"]
    assert len(captured) == 1
    assert captured[0]["message"] == "at it"
