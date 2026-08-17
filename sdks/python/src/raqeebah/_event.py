"""Building an event, and packing events into a batch.

A port of ``crates/core/src/event.rs``. The wire shape and every ceiling here is
the server's, not a preference.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Any

INIT = "init"
LOG = "log"
SUCCESS = "success"
FAILURE = "failure"
FINISHED = "finished"

MAX_MESSAGE_BYTES = 1024 * 1024
"""The server's per-message ceiling (``MAX_MESSAGE_BYTES`` in
``crates/server/src/routes/events.rs``). A message over it is rejected with
``bad_request``, which is not retryable — so an untruncated line would be a
permanent poison pill in the buffer rather than a transient failure."""

MAX_BATCH_EVENTS = 100
"""Well under the server's ``MAX_BATCH_SIZE`` of 1000, so the count limit is
never the thing that fails."""

MAX_BATCH_BYTES = 1024 * 1024
"""Half of the server's 2 MiB per-request ingest limit. The margin covers the
``{"events":[…]}`` envelope and JSON escaping, which can double a message of
control characters."""

Metadata = dict[str, Any]


@dataclass(frozen=True)
class Event:
    idempotency_key: str
    run_id: str
    status: str
    metadata: Metadata
    timestamp: str
    # Absent, not null, for lifecycle events — see `serialise`.
    message: str | None = None


def idempotency_key(namespace: str, sequence: int) -> str:
    """``UNIQUE (run_id, idempotency_key, timestamp)`` is already scoped by run,
    so a per-run counter is sufficient and costs no entropy call per line — which
    matters at high line rates.

    The namespace is the caller's — ``cli`` for the wrapper, ``sdk`` for any SDK.
    It guards against an SDK inheriting a wrapper's ``run_id`` and numbering its
    own events from zero: the two would collide on
    ``(run_id, idempotency_key)`` and one side's events would be silently
    swallowed as duplicates. Nothing on the server reads the prefix; it is purely
    a client-side convention protecting a shared key space.
    """
    return f"{namespace}.{sequence}"


def lifecycle_event(
    namespace: str,
    run_id: str,
    sequence: int,
    status: str,
    metadata: Metadata | None,
) -> Event:
    """A lifecycle event: no message, and metadata the reader will want."""
    return Event(
        idempotency_key=idempotency_key(namespace, sequence),
        run_id=run_id,
        status=status,
        metadata=_as_object(metadata),
        timestamp=now(),
    )


def message_event(
    namespace: str,
    run_id: str,
    sequence: int,
    status: str,
    message: str,
    metadata: Metadata | None,
) -> Event:
    """An event carrying text.

    The message is truncated to the server's ceiling here rather than left to the
    caller, because an oversized message is not a transient failure — it is
    ``bad_request``, which is not retryable, and it would sit at the head of the
    queue forever. When that happens the metadata says so, because a truncated
    message is still evidence but is no longer a faithful copy.
    """
    # A copy, because the caller's dict may well be a constant they log on every
    # line; stamping `truncated` into it once would mark every later event.
    fields = dict(_as_object(metadata))

    original = len(message.encode("utf-8"))
    cut = truncate(message, MAX_MESSAGE_BYTES)
    if len(cut.encode("utf-8")) < original:
        fields["truncated"] = True
        fields["original_bytes"] = original

    return Event(
        idempotency_key=idempotency_key(namespace, sequence),
        run_id=run_id,
        status=status,
        message=cut,
        metadata=fields,
        timestamp=now(),
    )


def now() -> str:
    """The timestamp format the server parses.

    RFC 3339 with an explicit ``Z``. The offset is mandatory — chrono rejects a
    bare local time and an epoch number outright, and the rejection is
    ``bad_request``, which is not retryable.

    Six fractional digits, always. ``datetime.isoformat`` writes ``+00:00``
    rather than ``Z`` and drops the fraction entirely when microsecond is zero;
    both of those parse, but pinning one form keeps the three clients' output
    diffable against each other.
    """
    t = datetime.now(timezone.utc)
    return f"{t.strftime('%Y-%m-%dT%H:%M:%S')}.{t.microsecond:06d}Z"


def serialise(event: Event) -> str:
    """The wire shape the server parses.

    ``message`` is omitted rather than sent as null for lifecycle events; both
    deserialise to ``None``, but omitting keeps lifecycle events small, and there
    are two per run forever. Key order matches ``crates/core/src/event.rs`` so
    the clients' output can be diffed directly.

    ``separators`` removes the spaces ``json.dumps`` inserts by default, so the
    byte ceilings measured elsewhere are measured against what is actually sent.

    ``default=repr`` matters more than it looks. Rust's metadata is a
    ``serde_json::Value``, so it cannot contain anything unserialisable; Python's
    is whatever the caller passed, and ``logging``'s ``extra=`` in particular
    takes arbitrary objects. Raising there would mean a monitoring library
    turning an ordinary log line into an application error. A ``repr`` is still
    evidence, which is the same trade truncation makes.
    """
    wire: dict[str, Any] = {
        "idempotency_key": event.idempotency_key,
        "run_id": event.run_id,
        "status": event.status,
    }
    if event.message is not None:
        wire["message"] = event.message
    wire["metadata"] = event.metadata
    wire["timestamp"] = event.timestamp

    # `ensure_ascii=False` keeps non-Latin text as itself rather than as \uXXXX
    # escapes, which is both smaller and what the other two clients send.
    return json.dumps(wire, separators=(",", ":"), ensure_ascii=False, default=repr)


def truncate(text: str, max_bytes: int) -> str:
    """Cut a string to a byte ceiling without splitting a character.

    Works on the encoded bytes rather than on characters, because the server
    counts bytes. Walking back over continuation bytes rather than decoding with
    ``errors="ignore"`` is deliberate: the explicit form is the same one the Rust
    and Node clients use, which is what makes the identical test portable.
    """
    raw = text.encode("utf-8")
    if len(raw) <= max_bytes:
        return text

    # Continuation bytes are 0b10xxxxxx. If the byte at the cut is one, the
    # character it belongs to started earlier, so walk back to its lead byte.
    end = max_bytes
    while end > 0 and (raw[end] & 0xC0) == 0x80:
        end -= 1

    return raw[:end].decode("utf-8")


def pack(byte_lens: list[int], max_events: int, max_bytes: int) -> int:
    """How many of the leading payloads fit in one batch.

    Always at least one. A single event larger than the byte ceiling would
    otherwise never be selected, and the queue would stall on it forever with
    nothing in the logs to say why — the failure mode this returns ``1`` to
    avoid. Oversized events are handled downstream: the server rejects them, and
    the sender's bisection isolates and drops them with an explanation.
    """
    total = 0
    count = 0

    for length in byte_lens[:max_events]:
        # +1 for the comma separator between array elements.
        nxt = total + length + (1 if count > 0 else 0)
        if count > 0 and nxt > max_bytes:
            break
        total = nxt
        count += 1

    return min(max(count, 1), len(byte_lens))


def batch_body(payloads: list[str]) -> bytes:
    """Build the batch body from already-serialised payloads.

    The payloads are concatenated as text, never parsed and re-serialised.
    ``UNIQUE (run_id, idempotency_key, timestamp)`` in the events table includes
    the timestamp, so a retry whose timestamp differs by even its formatting
    inserts a duplicate instead of being recognised as the same event. Byte
    identity across attempts is what makes the buffer's crash recovery safe.
    """
    return ('{"events":[' + ",".join(payloads) + "]}").encode("utf-8")


def _as_object(value: object) -> Metadata:
    """Metadata that is not a JSON object becomes ``{}``, as it does in Rust.

    This is a library boundary: the value may have come from anywhere, and a
    list reaching the server as ``metadata`` would be stored and then read back
    by a dashboard that expects keys.
    """
    if not isinstance(value, dict):
        return {}
    return value
