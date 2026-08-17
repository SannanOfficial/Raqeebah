/**
 * Shared setup for the examples.
 *
 * Deliberately not a config file: an application already has its own way of
 * holding secrets, and these examples should not suggest that Raqeebah wants to
 * own that. Environment variables are the smallest thing that shows the shape
 * without proposing a pattern.
 */

import type { Buffering, Config } from "../src/index.ts";

/** The three things the SDK has no default for, read from the environment. */
export function config(buffer?: Buffering): Config {
  return {
    server: required("RAQEEBAH_SERVER", "the base URL of your server, e.g. https://logs.internal:3000"),
    serviceId: required(
      "RAQEEBAH_SERVICE_ID",
      "the service id shown beside the key in the dashboard",
    ),
    apiKey: required(
      "RAQEEBAH_API_KEY",
      "the rqb_… key shown once when the service was registered",
    ),
    // Omitted rather than passed as undefined, so the SDK's own default —
    // durable buffering into `.raqeebah` beside the process — applies.
    ...(buffer ? { buffer } : {}),
  };
}

/**
 * Exits rather than throwing: a missing variable is the reader's setup, not a
 * bug in the example, and a stack trace would bury the one line that helps.
 */
function required(name: string, what: string): string {
  const value = process.env[name];
  if (value === undefined || value.trim().length === 0) {
    console.error(`set ${name} — ${what}`);
    process.exit(2);
  }
  return value;
}
