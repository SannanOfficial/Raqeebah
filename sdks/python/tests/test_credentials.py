import uuid

import pytest

from raqeebah._credentials import normalise_service_id, validate_key_shape
from raqeebah._errors import ConfigError

GOOD = "rqb_" + "0123456789abcdef" * 4


def test_a_well_formed_key_passes() -> None:
    validate_key_shape(GOOD)


@pytest.mark.parametrize(
    "key",
    [
        pytest.param(f" {GOOD}", id="leading-space"),
        pytest.param(f"{GOOD}\n", id="trailing-newline"),
        pytest.param(GOOD[:40], id="truncated-copy"),
        pytest.param("6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30", id="service-id-instead"),
        pytest.param(GOOD.upper(), id="uppercase"),
    ],
)
def test_the_common_paste_mistakes_are_caught(key: str) -> None:
    with pytest.raises(ConfigError):
        validate_key_shape(key)


def test_each_rejection_names_the_mistake() -> None:
    """A single "invalid API key" would be no better than the server's
    ``bad_signature`` a minute later, which is the thing this check exists to
    improve on."""
    with pytest.raises(ConfigError, match="whitespace"):
        validate_key_shape(f" {GOOD}")
    with pytest.raises(ConfigError, match="rqb_"):
        validate_key_shape("nope")
    with pytest.raises(ConfigError, match="36"):
        validate_key_shape(GOOD[:40])
    # The prefix left alone, so this reaches the hex check rather than stopping
    # at the prefix one.
    with pytest.raises(ConfigError, match="lowercase hex"):
        validate_key_shape("rqb_" + GOOD[4:].upper())


def test_a_service_id_is_normalised_to_the_hyphenated_form() -> None:
    """Which is what ``Uuid::to_string`` produces on the other two clients, and
    what the dashboard shows."""
    expected = "6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30"
    assert normalise_service_id(expected) == expected
    assert normalise_service_id(f"  {expected}  ") == expected
    assert normalise_service_id(uuid.UUID(expected)) == expected
    # A form `uuid.UUID` accepts, normalised rather than passed through.
    assert normalise_service_id(expected.replace("-", "")) == expected


def test_a_service_id_that_is_not_a_uuid_is_refused() -> None:
    """Rust takes a ``Uuid`` and gets this from the compiler. Without the check,
    a project name in the service-id field reaches the server as
    ``invalid_api_key`` — which points at the key, not at the field that is
    actually wrong."""
    for bad in ("billing-worker", GOOD, ""):
        with pytest.raises(ConfigError, match="service id"):
            normalise_service_id(bad)
