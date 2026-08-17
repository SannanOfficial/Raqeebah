import { RaqeebahError } from "./error.ts";

const KEY_PREFIX = "rqb_";
const KEY_HEX_LEN = 64;

const LOWERCASE_HEX = /^[0-9a-f]+$/;
const UUID =
  /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/;

/**
 * Checks an API key's shape before any network call.
 *
 * A mistyped or half-pasted key is the common case at setup time, and catching
 * it here costs nothing and explains itself. The alternative is a
 * `bad_signature` from the server up to a minute later, which says nothing
 * about what is actually wrong.
 *
 * The format is fixed by `keys::generate_api_key` in
 * `crates/server/src/keys.rs`: the `rqb_` prefix plus 32 bytes of entropy,
 * hex-encoded lowercase.
 */
export function validateKeyShape(key: string): void {
  if (key !== key.trim()) {
    throw RaqeebahError.config(
      "the API key has leading or trailing whitespace. " +
        "Copy it again without the surrounding space.",
    );
  }

  if (!key.startsWith(KEY_PREFIX)) {
    throw RaqeebahError.config(
      `that does not look like a Raqeebah API key — it should start with '${KEY_PREFIX}'.`,
    );
  }

  const hex = key.slice(KEY_PREFIX.length);

  if (hex.length !== KEY_HEX_LEN) {
    throw RaqeebahError.config(
      `the API key should be '${KEY_PREFIX}' followed by ${KEY_HEX_LEN} hex characters, ` +
        `but this one has ${hex.length}. It may have been truncated when copied.`,
    );
  }

  if (!LOWERCASE_HEX.test(hex)) {
    throw RaqeebahError.config(
      "the API key contains characters that are not lowercase hex.",
    );
  }
}

/**
 * Checks the service id before any network call, for the same reason.
 *
 * Rust takes a `Uuid` and gets this from the type system. TypeScript has only
 * `string`, so the check that the compiler was doing there has to happen here —
 * otherwise a project name pasted into the wrong field reaches the server as
 * `invalid_api_key`, which points at the key rather than at the id.
 */
export function validateServiceId(serviceId: string): void {
  if (!UUID.test(serviceId.trim())) {
    throw RaqeebahError.config(
      `the service id should be a UUID as shown in the dashboard, but this one is '${serviceId}'.`,
    );
  }
}
