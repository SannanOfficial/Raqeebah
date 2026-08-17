"""Deriving the HMAC key and signing a request body.

Mirrors ``crates/core/src/signing.rs`` and ``verify_signature`` in
``crates/server/src/auth.rs``. The three must not drift; ``tests/test_signing.py``
pins the same frozen vector both of the others do.
"""

from __future__ import annotations

import hashlib
import hmac

HEADER_SERVICE_ID = "x-service-id"
HEADER_TIMESTAMP = "x-timestamp"
HEADER_SIGNATURE = "x-signature"


def hmac_key(api_key: str) -> str:
    """Derive the HMAC key from an API key.

    The key is the hex *string* of the SHA-256 of the API key — the same value
    the server stores in ``services.api_key_hash`` — and its ASCII bytes are used
    directly as HMAC key material. See ``crates/server/src/auth.rs``, which does
    ``HmacSha256::new_from_slice(api_key_hash.as_bytes())``.

    Not a hardening step, and it must not be mistaken for one: this value is as
    usable as the API key itself.
    """
    return hashlib.sha256(api_key.encode("utf-8")).hexdigest()


def sign(key: str, timestamp: int, body: bytes) -> str:
    """Sign a request body for a given wall-clock second.

    The message is the decimal timestamp concatenated directly with the raw body
    bytes — no separator, no method, no path.

    The body passed here must be the exact bytes sent. Re-serialising between
    signing and sending would produce a valid signature over a different
    document, and the server would reject every request with ``bad_signature``.
    """
    mac = hmac.new(key.encode("ascii"), digestmod=hashlib.sha256)
    mac.update(str(timestamp).encode("ascii"))
    mac.update(body)
    return mac.hexdigest()
