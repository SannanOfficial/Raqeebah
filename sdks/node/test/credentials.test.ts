import assert from "node:assert/strict";
import { test } from "node:test";

import { validateKeyShape, validateServiceId } from "../src/credentials.ts";
import { RaqeebahError } from "../src/error.ts";

const GOOD =
  "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const rejected = (fn: () => void): RaqeebahError => {
  try {
    fn();
  } catch (e) {
    assert.ok(e instanceof RaqeebahError);
    assert.equal(e.kind, "config");
    return e;
  }
  throw new assert.AssertionError({ message: "expected a config error" });
};

test("a well-formed key passes", () => {
  assert.doesNotThrow(() => validateKeyShape(GOOD));
});

test("the common paste mistakes are caught", () => {
  // Whitespace from a double-click selection.
  rejected(() => validateKeyShape(` ${GOOD}`));
  rejected(() => validateKeyShape(`${GOOD}\n`));
  // A truncated copy.
  rejected(() => validateKeyShape(GOOD.slice(0, 40)));
  // Someone pasted the service id instead.
  rejected(() => validateKeyShape("6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30"));
  // Uppercase hex is not what the server generates, so it is not the key.
  rejected(() => validateKeyShape(GOOD.toUpperCase()));
});

/**
 * Each rejection has to say which mistake it was. A single "invalid API key"
 * would be no better than the server's `bad_signature` a minute later, which is
 * the thing this check exists to improve on.
 */
test("each rejection names the mistake", () => {
  assert.match(rejected(() => validateKeyShape(` ${GOOD}`)).message, /whitespace/);
  assert.match(rejected(() => validateKeyShape("nope")).message, /rqb_/);
  assert.match(rejected(() => validateKeyShape(GOOD.slice(0, 40))).message, /36/);
  // The prefix left alone, so this reaches the hex check rather than stopping at
  // the prefix one.
  assert.match(
    rejected(() => validateKeyShape("rqb_" + GOOD.slice(4).toUpperCase())).message,
    /lowercase hex/,
  );
});

/**
 * Rust takes a `Uuid` and gets this from the compiler. Here the check has to be
 * explicit, or a project name in the service-id field reaches the server as
 * `invalid_api_key` — which points at the key, not at the field that is wrong.
 */
test("a service id that is not a uuid is refused", () => {
  assert.doesNotThrow(() =>
    validateServiceId("6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30"),
  );
  rejected(() => validateServiceId("billing-worker"));
  rejected(() => validateServiceId(GOOD));
  rejected(() => validateServiceId(""));
});
