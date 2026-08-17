import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { VERSION } from "../src/version.ts";

/**
 * `VERSION` is a literal because the published bundle has a different layout
 * from the source tree, and a relative read of `package.json` that works in one
 * fails in the other. This is what stops it drifting: the version reaches the
 * dashboard in every ambient run's metadata, and a stale one there is a lie
 * about which client produced the run.
 */
test("the reported version matches package.json", () => {
  const path = fileURLToPath(new URL("../package.json", import.meta.url));
  const pkg = JSON.parse(readFileSync(path, "utf8")) as { version: string };
  assert.equal(VERSION, pkg.version);
});
