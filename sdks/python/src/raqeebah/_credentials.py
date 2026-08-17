"""Catching a mistyped credential before any network call."""

from __future__ import annotations

import re
import uuid

from ._errors import ConfigError

_KEY_PREFIX = "rqb_"
_KEY_HEX_LEN = 64
_LOWERCASE_HEX = re.compile(r"\A[0-9a-f]+\Z")


def validate_key_shape(key: str) -> None:
    """Check an API key's shape.

    A mistyped or half-pasted key is the common case at setup time, and catching
    it here costs nothing and explains itself. The alternative is a
    ``bad_signature`` from the server up to a minute later, which says nothing
    about what is actually wrong.

    The format is fixed by ``keys::generate_api_key`` in
    ``crates/server/src/keys.rs``: the ``rqb_`` prefix plus 32 bytes of entropy,
    hex-encoded lowercase.
    """
    if key != key.strip():
        raise ConfigError(
            "the API key has leading or trailing whitespace. "
            "Copy it again without the surrounding space."
        )

    if not key.startswith(_KEY_PREFIX):
        raise ConfigError(
            f"that does not look like a Raqeebah API key — "
            f"it should start with {_KEY_PREFIX!r}."
        )

    body = key[len(_KEY_PREFIX) :]

    if len(body) != _KEY_HEX_LEN:
        raise ConfigError(
            f"the API key should be {_KEY_PREFIX!r} followed by {_KEY_HEX_LEN} hex "
            f"characters, but this one has {len(body)}. "
            "It may have been truncated when copied."
        )

    if not _LOWERCASE_HEX.match(body):
        raise ConfigError("the API key contains characters that are not lowercase hex.")


def normalise_service_id(service_id: str | uuid.UUID) -> str:
    """Check the service id, and render it the way the server's header parser wants.

    Rust takes a ``Uuid`` and gets this from the type system; Python has to ask.
    Without it, a project name pasted into the wrong field reaches the server as
    ``invalid_api_key``, which points at the key rather than at the field that is
    actually wrong.

    The returned form is hyphenated lowercase, which is what ``Uuid::to_string``
    produces on the other two clients.
    """
    if isinstance(service_id, uuid.UUID):
        return str(service_id)

    try:
        return str(uuid.UUID(service_id.strip()))
    except (ValueError, AttributeError) as e:
        raise ConfigError(
            f"the service id should be a UUID as shown in the dashboard, "
            f"but this one is {service_id!r}."
        ) from e
