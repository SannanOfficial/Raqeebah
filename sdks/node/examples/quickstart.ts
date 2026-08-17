/**
 * The smallest complete program: connect, record a few lines, shut down.
 *
 * ```text
 * export RAQEEBAH_SERVER=https://logs.internal:3000
 * export RAQEEBAH_SERVICE_ID=…
 * export RAQEEBAH_API_KEY=rqb_…
 *
 * node examples/quickstart.ts
 * ```
 *
 * This sends real events to a real server. After it runs, the dashboard shows
 * one run — the *ambient* run, opened by `connect` and left open — with an `init`
 * event and the three lines below.
 */

import { Raqeebah } from "../src/index.ts";
import { config } from "./common.ts";

// `connect` is not just construction. It checks the key's shape locally, then
// makes a real `POST /services/whoami` call, so a wrong key fails here — in
// front of you — instead of surfacing later as a signature rejection on a
// background loop the application never sees.
const raqeebah = await Raqeebah.connect(config());

console.log(`connected; the ambient run is ${raqeebah.runId}`);

// Resolves once the event is committed to the buffer, *not* once the server has
// it. Delivery happens on a background loop and its troubles go to a Reporter —
// see the `delivery-health` example. A logging call is the wrong place to
// discover that a monitoring server is down.
await raqeebah.log("quickstart started");

await raqeebah.logWith("reticulating splines", { splines: 42, phase: "warmup" });

await raqeebah.log("quickstart finished");

// Not optional. Node's `exit` event is synchronous and cannot drain, so without
// this the last events wait for the next start instead of going out now. The
// timeout is what stops a process hanging on its way out because the monitoring
// server is down.
await raqeebah.shutdown(5_000);

console.log("everything recorded has reached the server");
