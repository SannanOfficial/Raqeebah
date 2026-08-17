import { createHash, createHmac } from "node:crypto";

export const HEADER_SERVICE_ID = "x-service-id";
export const HEADER_TIMESTAMP = "x-timestamp";
export const HEADER_SIGNATURE = "x-signature";

/**
 * Derives the HMAC key from an API key.
 *
 * The key is the hex *string* of the SHA-256 of the API key — the same value
 * the server stores in `services.api_key_hash` — and its ASCII bytes are used
 * directly as HMAC key material. See `crates/server/src/auth.rs`, which does
 * `HmacSha256::new_from_slice(api_key_hash.as_bytes())`.
 *
 * Not a hardening step, and it must not be mistaken for one: this value is as
 * usable as the API key itself.
 */
export function hmacKey(apiKey: string): string {
  return createHash("sha256").update(apiKey, "utf8").digest("hex");
}

/**
 * Signs a request body for a given wall-clock second.
 *
 * The message is the decimal timestamp concatenated directly with the raw body
 * bytes — no separator, no method, no path. Mirrors `verify_signature` in
 * `crates/server/src/auth.rs` and `sign` in `crates/core/src/signing.rs`; all
 * three must not drift.
 *
 * The body passed here must be the exact bytes sent. Re-serializing between
 * signing and sending would produce a valid signature over a different
 * document, and the server would reject every request with `bad_signature`.
 */
export function sign(
  key: string,
  timestampSeconds: number,
  body: Uint8Array,
): string {
  return createHmac("sha256", key)
    .update(String(timestampSeconds), "ascii")
    .update(body)
    .digest("hex");
}
