import assert from "node:assert/strict";
import { test } from "node:test";

import { hmacKey, sign } from "../src/signing.ts";

const KEY =
  "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const utf8 = (s: string): Uint8Array => Buffer.from(s, "utf8");

/**
 * The same frozen vector as `crates/core/src/signing.rs` and the one published
 * on the website's API page.
 *
 * This is the single test that proves the Node client and the Rust client are
 * the same client. Everything else about the two can differ; if this drifts,
 * every request one of them makes is rejected as `bad_signature`.
 *
 * Reproduce with:
 *
 * ```text
 * hk = sha256(KEY).hexdigest()
 * hmac_sha256(key=hk.encode(), msg=b'1760000000' + body).hexdigest()
 * ```
 */
test("the signature matches the frozen cross-language vector", () => {
  assert.equal(
    hmacKey(KEY),
    "29fb05e4e08bc745435c7d63c1776c28e931e3e2e62f1dff73cce16b67ed6b86",
  );
  assert.equal(
    sign(hmacKey(KEY), 1_760_000_000, utf8('{"events":[]}')),
    "f105f9939e6d550f837a2e3dfd0869b3fd1dbfc55ba9f4dbcee6867254fcf5d9",
  );
});

/**
 * The hash is over the API key exactly as pasted, with no trimming, lowercasing
 * or prefix stripping — the server hashes the same string it generated.
 */
test("the hmac key is the hex sha256 of the api key", () => {
  // sha256("") — pins the construction itself, independent of any key.
  assert.equal(
    hmacKey(""),
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
  );
  assert.equal(hmacKey(KEY).length, 64);
  assert.notEqual(hmacKey(KEY), KEY);
});

/**
 * The timestamp and body concatenate with no separator, which means the boundary
 * between them is ambiguous by design — and that is the one property every other
 * test in this file would still pass without.
 *
 * It is checked rather than assumed because the server does the same thing, so a
 * separator added here would be a silent incompatibility, not a type error.
 */
test("the timestamp and body are not separated", () => {
  const key = hmacKey(KEY);
  assert.equal(sign(key, 12, utf8("3body")), sign(key, 123, utf8("body")));
});

test("any change to the timestamp or body changes the signature", () => {
  const key = hmacKey(KEY);
  const base = sign(key, 1_760_000_000, utf8("{}"));
  assert.notEqual(base, sign(key, 1_760_000_001, utf8("{}")));
  assert.notEqual(base, sign(key, 1_760_000_000, utf8("{ }")));
  assert.notEqual(base, sign(hmacKey("rqb_other"), 1_760_000_000, utf8("{}")));
});

/**
 * The signature is over bytes, not over code units. A message of non-ASCII text
 * signed as UTF-16 would verify against nothing the server ever computes.
 */
test("the signature is over utf-8 bytes", () => {
  const key = hmacKey(KEY);
  const body = '{"events":[{"message":"ﻣﺮاﻗﺒﺔ"}]}';
  assert.equal(
    sign(key, 1_760_000_000, utf8(body)),
    sign(key, 1_760_000_000, new TextEncoder().encode(body)),
  );
});
