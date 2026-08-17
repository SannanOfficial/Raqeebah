import json
import re

from raqeebah._event import (
    INIT,
    LOG,
    MAX_BATCH_BYTES,
    MAX_BATCH_EVENTS,
    MAX_MESSAGE_BYTES,
    batch_body,
    idempotency_key,
    lifecycle_event,
    message_event,
    now,
    pack,
    serialise,
    truncate,
)


def test_packing_stops_at_the_count_limit() -> None:
    assert pack([10] * 500, MAX_BATCH_EVENTS, MAX_BATCH_BYTES) == 100


def test_packing_stops_at_the_byte_limit_while_under_the_count_limit() -> None:
    # Ten events of 300 bytes against a 1000-byte ceiling: three fit
    # (300 + 1 + 300 + 1 + 300 = 902), a fourth would not.
    assert pack([300] * 10, 100, 1000) == 3


def test_a_single_oversized_event_still_ships_alone() -> None:
    """The wedge this exists to prevent: an event too big for the ceiling must
    still be selected, so it reaches the server, gets rejected, and is isolated —
    rather than sitting at the head of the queue forever."""
    assert pack([5000], 100, 1000) == 1
    # And it does not drag a neighbour along with it.
    assert pack([5000, 10], 100, 1000) == 1


def test_packing_an_empty_queue_selects_nothing() -> None:
    assert pack([], 100, 1000) == 0


def test_a_packed_batch_body_stays_within_the_ceiling() -> None:
    payloads = [f'{{"n":{str(i).zfill(200)}}}' for i in range(50)]
    lens = [len(p.encode("utf-8")) for p in payloads]
    n = pack(lens, MAX_BATCH_EVENTS, 2000)
    assert len(batch_body(payloads[:n])) <= 2000 + 12


def test_the_batch_body_is_the_payloads_verbatim() -> None:
    assert batch_body(['{"a":1}', '{"b":2}']) == b'{"events":[{"a":1},{"b":2}]}'
    assert batch_body([]) == b'{"events":[]}'


def test_truncation_cuts_on_a_character_boundary() -> None:
    # "aéé" is 5 bytes: a(1) é(2) é(2). Cutting at 3 must not split the second é.
    cut = truncate("aéé", 3)
    assert cut == "aé"
    assert len(cut.encode("utf-8")) == 3


def test_truncation_never_splits_an_astral_character() -> None:
    """An emoji is one character and four UTF-8 bytes. Cutting at a byte offset
    inside it would produce something that is not decodable text at all."""
    cut = truncate("ab🙂", 4)
    assert cut == "ab"
    # Decodes cleanly, which is the property that matters.
    assert cut.encode("utf-8").decode("utf-8") == cut


def test_an_oversized_message_is_flagged_with_its_original_size() -> None:
    huge = "x" * (MAX_MESSAGE_BYTES + 100)
    event = message_event("sdk", "run", 0, LOG, huge, {})
    assert event.message is not None
    assert len(event.message.encode("utf-8")) == MAX_MESSAGE_BYTES
    assert event.metadata["truncated"] is True
    assert event.metadata["original_bytes"] == MAX_MESSAGE_BYTES + 100


def test_the_ceiling_is_measured_in_bytes_not_characters() -> None:
    """A message of two-byte characters measures half its real size in
    characters, so a character-count check would let a message the server rejects
    straight through — and ``bad_request`` is not retryable."""
    message = "é" * (MAX_MESSAGE_BYTES // 2 + 10)
    assert len(message) < MAX_MESSAGE_BYTES

    event = message_event("sdk", "run", 0, LOG, message, {})
    assert event.metadata["truncated"] is True
    assert event.message is not None
    assert len(event.message.encode("utf-8")) <= MAX_MESSAGE_BYTES


def test_an_ordinary_message_keeps_its_metadata_and_gains_no_flags() -> None:
    event = message_event("sdk", "run", 7, LOG, "hello", {"a": 1})
    assert event.message == "hello"
    assert event.metadata == {"a": 1}
    assert event.idempotency_key == "sdk.7"
    assert event.status == LOG


def test_the_callers_metadata_dict_is_not_mutated() -> None:
    """It may well be a constant the application logs on every line, and stamping
    ``truncated`` into it once would mark every later event with it."""
    metadata = {"a": 1}
    message_event("sdk", "run", 0, LOG, "x" * (MAX_MESSAGE_BYTES + 1), metadata)
    assert metadata == {"a": 1}


def test_idempotency_keys_are_unique_within_a_run_and_namespaced() -> None:
    """The namespace is what keeps a CLI wrapper and an SDK inside the same
    process from numbering into each other's key space."""
    assert idempotency_key("cli", 0) != idempotency_key("cli", 1)
    assert idempotency_key("cli", 0).startswith("cli.")
    assert idempotency_key("cli", 0) != idempotency_key("sdk", 0)


def test_the_serialised_event_matches_the_servers_request_shape() -> None:
    """``message`` is omitted rather than sent as null for lifecycle events; both
    deserialise to ``None``, but omitting keeps lifecycle events small, and there
    are two per run forever."""
    event = lifecycle_event("cli", "run-1", 0, INIT, {"pid": 42})
    value = json.loads(serialise(event))

    assert value["idempotency_key"] == "cli.0"
    assert value["run_id"] == "run-1"
    assert value["status"] == "init"
    assert value["metadata"] == {"pid": 42}
    assert "message" not in value
    assert "T" in value["timestamp"]


def test_the_timestamp_carries_an_explicit_utc_offset() -> None:
    """chrono rejects a bare local time and an epoch number outright, and the
    rejection is ``bad_request`` — not retryable, so every event would be dropped
    one bisection at a time."""
    assert re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{6}Z", now())


def test_the_serialised_form_is_compact() -> None:
    """The byte ceilings are measured against what is actually sent, so the
    spaces ``json.dumps`` inserts by default must not be there."""
    event = lifecycle_event("sdk", "r", 0, INIT, {"a": 1, "b": 2})
    assert ", " not in serialise(event)
    assert '": ' not in serialise(event)


def test_metadata_that_is_not_an_object_becomes_an_empty_object() -> None:
    assert message_event("sdk", "r", 0, LOG, "m", [1, 2]).metadata == {}  # type: ignore[arg-type]
    assert lifecycle_event("sdk", "r", 0, INIT, None).metadata == {}


def test_an_unserialisable_metadata_value_becomes_its_repr() -> None:
    """``logging``'s ``extra=`` takes arbitrary objects. Raising on one would mean
    a monitoring library turning an ordinary log line into an application
    error."""

    class Opaque:
        def __repr__(self) -> str:
            return "<opaque>"

    event = message_event("sdk", "r", 0, LOG, "m", {"thing": Opaque()})
    assert json.loads(serialise(event))["metadata"]["thing"] == "<opaque>"


def test_non_latin_text_survives_unescaped() -> None:
    """Smaller on the wire than ``\\uXXXX`` escapes, and the same as what the
    other two clients send."""
    event = message_event("sdk", "r", 0, LOG, "مراقبة", {})
    assert "مراقبة" in serialise(event)
