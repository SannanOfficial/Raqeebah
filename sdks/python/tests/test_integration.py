"""The whole path, against a server that checks the signature the way the real
one does.

Everything else in this suite tests a piece. This tests that the pieces add up:
that the bytes signed are the bytes sent, that the headers are the ones
``crates/server/src/auth.rs`` reads, that a 2xx clears the buffer, and that a
``bad_request`` costs exactly the event that caused it.
"""

from __future__ import annotations

import hashlib
import hmac
import json
import threading
import time
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

import pytest

from raqeebah import Buffering, Config, ConfigError, FlushTimeout, Raqeebah, Reporter
from raqeebah._errors import ServerError, TransportError
from raqeebah._sender import Trouble

API_KEY = "rqb_" + "0123456789abcdef" * 4
SERVICE_ID = "6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30"
HMAC_KEY = hashlib.sha256(API_KEY.encode()).hexdigest()


class Fake:
    """A stand-in server, verifying signatures exactly as the real one does."""

    def __init__(
        self,
        reject: str | None = None,
        stall: bool = False,
        fail_status: int | None = None,
    ) -> None:
        self.received: list[dict[str, Any]] = []
        self.paths: list[str] = []
        self.reject = reject
        self.stall = stall
        # Answers the handshake, then refuses every batch. Standing in for a
        # server that goes down *after* connect, which is the case the Reporter
        # exists for — and more honest than closing the listener, since an
        # established keep-alive connection survives that.
        self.fail_status = fail_status
        self._lock = threading.Lock()

        fake = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *args: Any) -> None:  # keep the test output clean
                pass

            def _answer(self, status: int, payload: object) -> None:
                body = json.dumps(payload).encode()
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            # The name is BaseHTTPRequestHandler's, not a choice.
            def do_POST(self) -> None:
                body = self.rfile.read(int(self.headers.get("content-length", 0)))

                # The same checks the real server makes, in the order it makes
                # them.
                if self.headers.get("x-service-id") != SERVICE_ID:
                    return self._answer(
                        401, {"error": "invalid_api_key", "message": "unknown service"}
                    )

                stamp = self.headers.get("x-timestamp", "")
                if not stamp.lstrip("-").isdigit():
                    return self._answer(
                        401, {"error": "stale_timestamp", "message": "not an integer"}
                    )
                if abs(int(time.time()) - int(stamp)) > 60:
                    return self._answer(
                        401,
                        {"error": "stale_timestamp", "message": "outside the window"},
                    )

                expected = hmac.new(
                    HMAC_KEY.encode(), stamp.encode() + body, hashlib.sha256
                ).hexdigest()
                if self.headers.get("x-signature") != expected:
                    return self._answer(
                        401, {"error": "bad_signature", "message": "does not verify"}
                    )

                if self.path == "/services/whoami":
                    return self._answer(
                        200,
                        {
                            "service_id": SERVICE_ID,
                            "project_id": SERVICE_ID,
                            "project_name": "billing",
                            "process_name": "worker",
                        },
                    )

                if self.path.endswith("/events/batch"):
                    if fake.stall:
                        # Not answered inside any shutdown window a test uses,
                        # which is what a bounded shutdown has to cope with.
                        time.sleep(5)
                        return None

                    if fake.fail_status is not None:
                        return self._answer(
                            fake.fail_status,
                            {
                                "error": "internal_error",
                                "message": "the database is unavailable",
                            },
                        )

                    events = json.loads(body.decode())["events"]

                    if fake.reject and any(
                        e.get("message") == fake.reject for e in events
                    ):
                        return self._answer(
                            400,
                            {
                                "error": "bad_request",
                                "message": "message exceeds 1048576 bytes",
                            },
                        )

                    with fake._lock:
                        fake.received.extend(events)
                        fake.paths.append(self.path)

                    return self._answer(
                        200,
                        {
                            "results": [
                                {
                                    "sequence_number": i,
                                    "chain_hash": "0" * 64,
                                    "inserted": True,
                                }
                                for i, _ in enumerate(events)
                            ],
                            "inserted": len(events),
                            "duplicates": 0,
                        },
                    )

                return self._answer(
                    404, {"error": "not_found", "message": "no such route"}
                )

        self._server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self._server.daemon_threads = True
        # Without this, `server_close` joins every handler thread — and a
        # keep-alive connection's handler is blocked reading the next request, so
        # closing the fake server would wait out the client's 30-second socket
        # timeout on every test that used one.
        self._server.block_on_close = False
        self._thread = threading.Thread(target=self._server.serve_forever, daemon=True)
        self._thread.start()

    @property
    def url(self) -> str:
        host, port = self._server.server_address[:2]
        return f"http://{host}:{port}"

    def close(self) -> None:
        self._server.shutdown()
        self._server.server_close()


@pytest.fixture
def fake() -> Iterator[Fake]:
    server = Fake()
    try:
        yield server
    finally:
        server.close()


def connect(server: str) -> Raqeebah:
    return Raqeebah.connect(
        Config(
            server=server,
            service_id=SERVICE_ID,
            api_key=API_KEY,
            # In memory, so a test never writes a database beside the source
            # tree. The delivery path under test is the same either way.
            buffer=Buffering.in_memory(),
        )
    )


def test_events_reach_a_server_that_verifies_the_signature(fake: Fake) -> None:
    raqeebah = connect(fake.url)
    try:
        raqeebah.log("gathering yesterday's rows")
        raqeebah.log_with("rows gathered", {"rows": 18_204})

        run = raqeebah.run("nightly-report")
        run.success()

        raqeebah.shutdown(5.0)

        assert len(fake.received) == 5, "init, two logs, run init, run success"

        ambient = [e for e in fake.received if e["run_id"] == raqeebah.run_id]
        assert ambient[0]["status"] == "init"
        assert ambient[0]["metadata"]["sdk"] == "python"
        assert ambient[1]["message"] == "gathering yesterday's rows"
        assert ambient[2]["metadata"]["rows"] == 18_204

        run_events = [e for e in fake.received if e["run_id"] == run.id]
        assert [e["status"] for e in run_events] == ["init", "success"]
        assert run_events[0]["metadata"]["name"] == "nightly-report"

        # Everything acknowledged, so nothing is left waiting.
        assert raqeebah._test_buffer.pending() == 0
    finally:
        raqeebah._teardown()


def test_a_trailing_slash_on_the_server_url_is_harmless(fake: Fake) -> None:
    """It must not produce ``//events/batch``, and it is the single most likely
    thing to be in someone's environment variable."""
    raqeebah = connect(fake.url + "/")
    try:
        raqeebah.log("one")
        raqeebah.shutdown(5.0)

        # However many batches it took, every one went to the right path — a
        # doubled slash would have produced `//events/batch`.
        assert fake.paths and set(fake.paths) == {"/events/batch"}
        assert raqeebah._test_buffer.pending() == 0
    finally:
        raqeebah._teardown()


def test_one_refused_event_is_dropped_and_the_rest_still_arrive() -> None:
    """The bisection, end to end. One event the server will never accept is
    isolated and dropped; everything queued behind it is still delivered."""
    server = Fake(reject="poison")
    raqeebah = connect(server.url)
    try:
        for n in range(8):
            raqeebah.log("poison" if n == 4 else f"event {n}")

        raqeebah.shutdown(5.0)

        messages = [e.get("message") for e in server.received]
        assert "poison" not in messages, "the refused event must not be stored"
        for n in range(8):
            if n != 4:
                assert f"event {n}" in messages, f"event {n} must still arrive"

        assert raqeebah._test_buffer.pending() == 0, "the queue is not wedged"
        assert raqeebah._test_buffer.dropped_events() == 1
    finally:
        raqeebah._teardown()
        server.close()


def test_a_credential_the_server_refuses_fails_at_connect(fake: Fake) -> None:
    """A wrong key fails in front of you, at ``connect``, rather than surfacing
    later as a rejected signature on the sender thread where the application never
    sees it. That is the entire reason the handshake exists."""
    with pytest.raises(ConfigError, match="invalid_api_key"):
        Raqeebah.connect(
            Config(
                server=fake.url,
                service_id="00000000-0000-4000-8000-000000000000",
                api_key=API_KEY,
                buffer=Buffering.in_memory(),
            )
        )


def test_an_unreachable_server_fails_at_connect_as_transport() -> None:
    with pytest.raises(TransportError):
        # Port 1 is reserved and refuses immediately.
        connect("http://127.0.0.1:1")


def test_shutdown_is_bounded_even_when_the_server_never_answers() -> None:
    """``shutdown(timeout)`` has to be a real bound, not an advisory one.

    The bound is twice the timeout: ``shutdown`` waits that long for the buffer
    to drain, then that long again for the sender to stop. Nowhere near the
    30-second request timeout it would otherwise sit out.
    """
    server = Fake(stall=True)
    raqeebah = connect(server.url)
    try:
        raqeebah.log("this will never be delivered")

        started = time.monotonic()
        with pytest.raises(FlushTimeout):
            raqeebah.shutdown(0.3)
        elapsed = time.monotonic() - started

        assert elapsed < 5.0, f"shutdown took {elapsed:.1f}s for a 0.3s timeout"
        assert raqeebah._test_buffer.pending() > 0, "the events are kept"

        # And tearing down must not block behind the request still in flight
        # either. This is the same bound seen from the other side: `atexit` runs
        # this, and an application's exit must not wait out a 30-second socket
        # timeout because a monitoring server stopped answering.
        started = time.monotonic()
        raqeebah._teardown()
        assert time.monotonic() - started < 5.0, "teardown waited for the request"
    finally:
        raqeebah._teardown()
        server.close()


def test_delivery_trouble_reaches_the_reporter_once_per_episode() -> None:
    """Not once per attempt. A sender that reported a retry every second during
    an outage would be worse than the outage."""

    class Recording:
        def __init__(self) -> None:
            self.failures: list[tuple[Trouble, str]] = []
            self.fatals: list[ServerError] = []

        def buffer_failed(self, message: str) -> None: ...
        def discarded(self, error: ServerError) -> None: ...
        def evicted(self, count: int) -> None: ...
        def recovered(self) -> None: ...
        def flush_timeout(self, timeout: float) -> None: ...

        def failing(self, trouble: Trouble, message: str) -> None:
            self.failures.append((trouble, message))

        def fatal(self, error: ServerError) -> None:
            self.fatals.append(error)

    # The handshake succeeds, and every batch after it is refused — a server that
    # went down after connect. Closing the listener would not do: the transport
    # keeps its connection alive, and an established one goes on being served.
    server = Fake(fail_status=503)
    reporter = Recording()
    raqeebah = Raqeebah.connect(
        Config(
            server=server.url,
            service_id=SERVICE_ID,
            api_key=API_KEY,
            buffer=Buffering.in_memory(),
            reporter=reporter,
        )
    )

    try:
        for n in range(20):
            raqeebah.log(f"event {n}")

        with pytest.raises(FlushTimeout):
            raqeebah.shutdown(1.5)

        assert len(reporter.failures) == 1, reporter.failures
        assert reporter.failures[0][0] is Trouble.UNREACHABLE
        assert reporter.fatals == []
        # The whole point: nothing was lost, it is just still waiting.
        assert raqeebah._test_buffer.pending() == 21
    finally:
        raqeebah._teardown()
        server.close()


def test_the_reporter_protocol_is_satisfied_by_a_plain_class() -> None:
    """``Reporter`` is a Protocol, so an application supplies any object with the
    six methods — no base class to import, no inheritance to arrange."""

    class Mine:
        def buffer_failed(self, message: str) -> None: ...
        def discarded(self, error: ServerError) -> None: ...
        def evicted(self, count: int) -> None: ...
        def failing(self, trouble: Trouble, message: str) -> None: ...
        def recovered(self) -> None: ...
        def fatal(self, error: ServerError) -> None: ...
        def flush_timeout(self, timeout: float) -> None: ...

    assert isinstance(Mine(), Reporter)
