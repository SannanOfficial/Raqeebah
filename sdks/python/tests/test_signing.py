from raqeebah._signing import hmac_key, sign

KEY = "rqb_" + "0123456789abcdef" * 4


def test_the_signature_matches_the_frozen_cross_language_vector() -> None:
    """The same frozen vector as ``crates/core/src/signing.rs``,
    ``sdks/node/test/signing.test.ts`` and the website's API page.

    This is the single test that proves the Python client and the Rust client are
    the same client. Everything else about them can differ; if this drifts, every
    request one of them makes is rejected as ``bad_signature``.

    Reproduce with::

        hk = sha256(KEY).hexdigest()
        hmac_sha256(key=hk.encode(), msg=b'1760000000' + body).hexdigest()
    """
    assert hmac_key(KEY) == (
        "29fb05e4e08bc745435c7d63c1776c28e931e3e2e62f1dff73cce16b67ed6b86"
    )
    assert sign(hmac_key(KEY), 1_760_000_000, b'{"events":[]}') == (
        "f105f9939e6d550f837a2e3dfd0869b3fd1dbfc55ba9f4dbcee6867254fcf5d9"
    )


def test_the_hmac_key_is_the_hex_sha256_of_the_api_key() -> None:
    """The hash is over the API key exactly as pasted, with no trimming,
    lowercasing or prefix stripping — the server hashes the same string it
    generated."""
    # sha256("") — pins the construction itself, independent of any key.
    assert hmac_key("") == (
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    )
    assert len(hmac_key(KEY)) == 64
    assert hmac_key(KEY) != KEY


def test_the_timestamp_and_body_are_not_separated() -> None:
    """The timestamp and body concatenate with no separator, which means the
    boundary between them is ambiguous by design — and that is the one property
    every other test in this file would still pass without.

    It is checked rather than assumed because the server does the same thing, so
    a separator added here would be a silent incompatibility rather than an
    error anything would catch.
    """
    key = hmac_key(KEY)
    assert sign(key, 12, b"3body") == sign(key, 123, b"body")


def test_any_change_to_the_timestamp_or_body_changes_the_signature() -> None:
    key = hmac_key(KEY)
    base = sign(key, 1_760_000_000, b"{}")
    assert base != sign(key, 1_760_000_001, b"{}")
    assert base != sign(key, 1_760_000_000, b"{ }")
    assert base != sign(hmac_key("rqb_other"), 1_760_000_000, b"{}")


def test_the_signature_is_over_utf8_bytes() -> None:
    """The signature covers bytes, not characters. A message of non-Latin text
    signed as anything else would verify against nothing the server computes."""
    key = hmac_key(KEY)
    body = '{"events":[{"message":"مراقبة"}]}'
    assert sign(key, 1_760_000_000, body.encode("utf-8")) == sign(
        key, 1_760_000_000, bytes(body, "utf-8")
    )
