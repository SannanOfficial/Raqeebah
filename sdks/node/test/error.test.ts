import assert from "node:assert/strict";
import { test } from "node:test";

import { ServerError, classify } from "../src/error.ts";
import { parseError, parseRetryAfter, summarise } from "../src/transport.ts";

test("credential failures are fatal", () => {
  for (const code of [
    "invalid_api_key",
    "bad_signature",
    "service_revoked",
    "unauthenticated",
    "forbidden",
    "not_found",
  ]) {
    assert.equal(classify(401, code), "fatal", `${code} must not be retried forever`);
  }
});

test("transient failures retry", () => {
  assert.equal(classify(429, "rate_limited"), "retry");
  assert.equal(classify(401, "stale_timestamp"), "retry");
  assert.equal(classify(500, "internal_error"), "retry");
  assert.equal(classify(502, ""), "retry");
  assert.equal(classify(503, "unrecognised_future_code"), "retry");
});

test("bad_request is malformed, not fatal or retryable", () => {
  // Retrying wedges the queue; treating it as fatal discards a whole buffer over
  // one oversized line. Neither is right.
  assert.equal(classify(400, "bad_request"), "malformed");
});

/**
 * The sender tells a throttle from an outage by the rendered error's prefix, so
 * the rendering is load-bearing rather than cosmetic.
 */
test("a server error renders as code, status and message", () => {
  const e = new ServerError(429, "rate_limited", "slow down");
  assert.equal(e.message, "rate_limited (429): slow down");
  assert.ok(e.message.startsWith("rate_limited"));
});

test("the error envelope is read when present", () => {
  const e = parseError(
    403,
    '{"error":"service_revoked","message":"service is revoked"}',
  );
  assert.equal(e.code, "service_revoked");
  assert.equal(e.status, 403);
  assert.equal(e.message, "service_revoked (403): service is revoked");
});

/**
 * axum's extractor rejections are plain text, and a proxy's are HTML. Neither
 * may swallow the status code, because the status is what the caller still has
 * to act on.
 */
test("a non-json error body still yields the status", () => {
  const e = parseError(415, "Expected request with `Content-Type: application/json`");
  assert.equal(e.status, 415);
  assert.equal(e.code, "");
  assert.ok(e.message.includes("Content-Type"));

  assert.ok(
    parseError(502, "").message.includes("the server returned no explanation"),
  );
});

/**
 * Valid JSON that is not the envelope — a proxy answering `{"ok":false}`, say —
 * must not be read as an envelope with undefined fields.
 */
test("json that is not the envelope falls back to a summary", () => {
  const e = parseError(502, '{"ok":false}');
  assert.equal(e.code, "");
  assert.ok(e.message.includes('{"ok":false}'));
});

test("a long error page is summarised", () => {
  const html = "<html>" + "x".repeat(5000);
  assert.ok(summarise(html).length < 400);
  assert.ok(summarise(html).endsWith("…"));
  assert.equal(summarise("   "), "the server returned no explanation");
});

/** The server sends whole seconds, so that is what is read. */
test("a Retry-After in seconds is read", () => {
  assert.equal(parseRetryAfter("7"), 7);
  assert.equal(parseRetryAfter("  7  "), 7);
  assert.equal(parseRetryAfter("1"), 1);
  assert.equal(
    parseError(429, '{"error":"rate_limited","message":"slow down"}', 3)
      .retryAfter,
    3,
  );
});

/**
 * HTTP also permits a date, and a proxy in front may send one. Guessing at it
 * would be worse than having no hint: the sender's own backoff is a sound
 * fallback, and a misparsed date is not.
 */
test("anything that is not whole seconds is ignored", () => {
  for (const header of [
    "Wed, 21 Oct 2026 07:28:00 GMT",
    "",
    "soon",
    "-5",
    "1.5",
    "1s",
    "0x10",
  ]) {
    assert.equal(parseRetryAfter(header), undefined, JSON.stringify(header));
  }
  assert.equal(parseRetryAfter(null), undefined);
});

/**
 * A broken or hostile intermediary must not be able to park a sender for hours
 * by answering with one large number.
 */
test("an absurd Retry-After is clamped", () => {
  assert.equal(parseRetryAfter("86400"), 60);
  assert.equal(parseRetryAfter("999999999999"), 60);
});
