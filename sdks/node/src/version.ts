/**
 * Reported in the ambient run's `init` metadata, so the dashboard can say which
 * client produced a run.
 *
 * A literal rather than a read of `package.json`: the published bundle has a
 * different layout from the source tree, and a relative read that works in one
 * fails in the other. `test/version.test.ts` asserts it still matches
 * `package.json`, so it cannot drift silently.
 */
export const VERSION = "0.1.0";
