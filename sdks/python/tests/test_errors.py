import pytest

from raqeebah._errors import (
    BufferFailure,
    ConfigError,
    FlushTimeout,
    RaqeebahError,
    ServerError,
    TransportError,
    classify,
)
from raqeebah._transport import parse_error, parse_retry_after, summarise


@pytest.mark.parametrize(
    "code",
    [
        "invalid_api_key",
        "bad_signature",
        "service_revoked",
        "unauthenticated",
        "forbidden",
        "not_found",
    ],
)
def test_credential_failures_are_fatal(code: str) -> None:
    assert classify(401, code) == "fatal", f"{code} must not be retried forever"


def test_transient_failures_retry() -> None:
    assert classify(429, "rate_limited") == "retry"
    assert classify(401, "stale_timestamp") == "retry"
    assert classify(500, "internal_error") == "retry"
    assert classify(502, "") == "retry"
    assert classify(503, "unrecognised_future_code") == "retry"


def test_bad_request_is_malformed_not_fatal_or_retryable() -> None:
    """Retrying wedges the queue; treating it as fatal discards a whole buffer
    over one oversized line. Neither is right."""
    assert classify(400, "bad_request") == "malformed"


def test_a_server_error_renders_as_code_status_and_message() -> None:
    """The sender tells a throttle from an outage by the rendered error's prefix,
    so the rendering is load-bearing rather than cosmetic."""
    e = ServerError(429, "rate_limited", "slow down")
    assert str(e) == "rate_limited (429): slow down"
    assert str(e).startswith("rate_limited")
    assert e.status == 429
    assert e.detail == "slow down"


def test_every_error_is_catchable_as_one() -> None:
    """``except RaqeebahError`` has to be enough for a caller who does not want to
    enumerate the cases, which is most of them."""
    for error in (
        ConfigError("x"),
        BufferFailure("x"),
        TransportError("x"),
        FlushTimeout(3),
        ServerError(500, "internal_error", "x"),
    ):
        assert isinstance(error, RaqeebahError)


def test_a_flush_timeout_carries_what_was_left() -> None:
    e = FlushTimeout(201)
    assert e.pending == 201
    assert "201" in str(e)


def test_the_error_envelope_is_read_when_present() -> None:
    e = parse_error(403, '{"error":"service_revoked","message":"service is revoked"}')
    assert e.code == "service_revoked"
    assert e.status == 403
    assert str(e) == "service_revoked (403): service is revoked"


def test_a_non_json_error_body_still_yields_the_status() -> None:
    """axum's extractor rejections are plain text, and a proxy's are HTML.
    Neither may swallow the status code, because the status is what the caller
    still has to act on."""
    e = parse_error(415, "Expected request with `Content-Type: application/json`")
    assert e.status == 415
    assert e.code == ""
    assert "Content-Type" in str(e)

    assert "the server returned no explanation" in str(parse_error(502, ""))


def test_json_that_is_not_the_envelope_falls_back_to_a_summary() -> None:
    """A proxy answering ``{"ok":false}`` must not be read as an envelope with
    missing fields."""
    e = parse_error(502, '{"ok":false}')
    assert e.code == ""
    assert '{"ok":false}' in str(e)


def test_a_long_error_page_is_summarised() -> None:
    html = "<html>" + "x" * 5000
    assert len(summarise(html)) < 400
    assert summarise(html).endswith("…")
    assert summarise("   ") == "the server returned no explanation"


def test_a_retry_after_in_seconds_is_read() -> None:
    """The server sends whole seconds, so that is what is read."""
    assert parse_retry_after("7") == 7
    assert parse_retry_after("  7  ") == 7
    assert parse_retry_after("1") == 1
    assert (
        parse_error(
            429, '{"error":"rate_limited","message":"slow down"}', 3
        ).retry_after
        == 3
    )


@pytest.mark.parametrize(
    "header",
    [
        pytest.param("Wed, 21 Oct 2026 07:28:00 GMT", id="http-date"),
        pytest.param("", id="empty"),
        pytest.param("soon", id="words"),
        pytest.param("-5", id="negative"),
        pytest.param("1.5", id="fractional"),
        pytest.param("1s", id="with-unit"),
        pytest.param("+5", id="signed"),
        pytest.param("1_0", id="underscored"),
        # An Arabic-Indic digit seven. `str.isdigit()` says yes and `int()`
        # parses it, so the ASCII check is what keeps it out.
        pytest.param("\u0667", id="non-ascii-digit"),
    ],
)
def test_anything_that_is_not_whole_seconds_is_ignored(header: str) -> None:
    """HTTP also permits a date, and a proxy in front may send one. Guessing at it
    would be worse than having no hint: the sender's own backoff is a sound
    fallback, and a misparsed date is not."""
    assert parse_retry_after(header) is None


def test_no_header_at_all_is_no_hint() -> None:
    assert parse_retry_after(None) is None
    assert parse_error(500, "boom").retry_after is None


def test_an_absurd_retry_after_is_clamped() -> None:
    """A broken or hostile intermediary must not be able to park a sender for
    hours by answering with one large number."""
    assert parse_retry_after("86400") == 60
    assert parse_retry_after("999999999999") == 60
