# @raqeebah/sdk

Send events to [Raqeebah](https://raqeebah.syedsannan.com) from inside your
application, rather than watching it from outside.

The CLI wraps a process and can only report what an exit code told it. An SDK is
called from within the work, so it knows what it was measuring and can assert
`success` or `failure` outright. This is the Node.js and TypeScript SDK; the Rust
one lives in [`crates/sdk`](../../crates/sdk) and behaves the same way.

## Add it

Not on npm yet. Build it from the repository:

```bash
git clone https://github.com/SannanOfficial/Raqeebah
cd Raqeebah/sdks/node && npm ci && npm run build
```

then depend on the directory (`npm i /path/to/Raqeebah/sdks/node`) or `npm pack`
it and install the tarball.

Node 22.5 or later, for `node:sqlite`. On 22.5 to 23.3 that builtin is behind
`--experimental-sqlite`; from 23.4 it needs no flag. No runtime dependencies —
`node:crypto`, `node:sqlite` and the global `fetch` are the whole of it.

## Use it

```ts
import { Raqeebah } from "@raqeebah/sdk";

const raqeebah = await Raqeebah.connect({
  server: "https://logs.internal:3000",
  serviceId,                                   // from the dashboard
  apiKey,                                      // the rqb_… key shown once
  buffer: { kind: "durable", dir: "/var/lib/myapp/raqeebah" },
});

// A run you drive yourself.
const run = await raqeebah.run("nightly-report");
await run.log("gathering yesterday's rows");
await run.success();

// Or the same thing around some work.
await raqeebah.track("nightly-report", () => generateReport());

await raqeebah.shutdown(5_000);
```

`connect` is a real handshake, not just construction — it calls
`POST /services/whoami`, so a wrong key fails in front of you rather than
surfacing later as a rejected signature on a background loop. It also opens an
*ambient* run that stays open for the life of the process; bare
`raqeebah.log(…)` calls and both logging hooks attach to that one.

`track` returns your work's own value untouched and rethrows what it threw —
Raqeebah watches the work rather than taking part in it, so a recording problem
never becomes your failure. Those problems go to a `Reporter` instead, which you
can supply to route them wherever your other operational messages go.

### What the guarantees are

`await raqeebah.log(…)` resolves once the event is **committed to the buffer**,
not once the server has it. An outage or a crash delays delivery rather than
losing it. Delivery happens on a background loop and its troubles are reported to
the `Reporter`, because a logging call is the wrong place to discover that a
monitoring server is down.

That guarantee depends on durable buffering. With `{ kind: "inMemory" }` there is
no disk, and unsent events die with the process — not delayed, gone.

**The shutdown is not optional.** Node's `exit` event is synchronous and cannot
drain, so without `flush` or `shutdown` whatever is still buffered waits for the
next start. What the SDK does instead is say so on the way out, through the
`Reporter`, so the omission is visible rather than silent.

`shutdown(timeout)` is bounded by roughly twice `timeout` in the worst case: it
waits that long for the buffer to drain, then that long again for the sender to
stop. Both bounds exist so a process never hangs on its way out because the
monitoring server is down.

## Logging hooks

Attach once at startup and every record through that logger is captured too, with
nothing else to change. Both attach to the ambient run.

```ts
import pino from "pino";
import { pinoStream } from "@raqeebah/sdk/pino";

const logger = pino(pino.multistream([
  { stream: process.stdout },
  { stream: pinoStream(raqeebah) },
]));
```

```ts
import winston from "winston";
import { RaqeebahTransport } from "@raqeebah/sdk/winston";

const logger = winston.createLogger({
  transports: [new winston.transports.Console(), new RaqeebahTransport(raqeebah)],
});
```

Both compose beside your existing output rather than replacing it. The winston
one needs `winston-transport`, declared as an optional peer dependency —
importing `@raqeebah/sdk` itself pulls in nothing.

Hooks record **without waiting for the commit**: a stream's `write` and a
transport's `log` are synchronous and cannot await, and blocking them would stall
the application to store a log line. A `flush` before exit covers the difference;
without one, the last few lines can be lost even with durable buffering.

**Point a hook at your own output only.** Rust's `tracing` layer earned this
warning the hard way: an unfiltered hook captures every library in the process,
including the HTTP stack the SDK sends over, and delivering those records emits
more of them. pino and winston make that harder to hit, since libraries do not
log through your logger unless you hand it to them. The trap that remains is
stderr — the default `Reporter` writes delivery trouble there, so an application
piping its stderr into its logger would queue a warning about the server being
down for the server that is down.

## Try it

`examples/` holds five runnable programs, one for one with the Rust SDK's. They
send real events, so they need a running server and a service registered in the
dashboard:

```bash
export RAQEEBAH_SERVER=https://logs.internal:3000
export RAQEEBAH_SERVICE_ID=[id from the dashboard]
export RAQEEBAH_API_KEY=[key shown once at registration]

node examples/quickstart.ts        # connect, log, shut down
node examples/tracked-job.ts       # runs, track, failures, throws
node examples/delivery-health.ts   # buffering and a custom Reporter
node examples/pino-hook.ts
node examples/winston-hook.ts
```

Start with `quickstart`; it is about thirty lines. `delivery-health` is the one to
read if you want to know what happens when the server is down — stop the server
while it runs and watch the reporter.

## Checks

```bash
npm run check    # eslint, tsc --noEmit, and node --test
npm run build    # dual ESM + CJS, and a smoke test that both actually load
```

The test that matters most is the frozen signing vector in
`test/signing.test.ts`. It is the same vector as
`crates/core/src/signing.rs` and the website's API page, and it is what proves
this client and the Rust client are the same client. If it drifts, every request
either of them makes is rejected as `bad_signature`.

## Where this differs from the Rust SDK

Everything above is the same in both. These are the places Node forced a choice,
and what was chosen:

- **`node:sqlite` prints one `ExperimentalWarning`** to stderr the first time a
  buffer is opened. It cannot be suppressed without silencing every warning in
  the host process, which is not a library's call to make. Run Node with
  `--disable-warning=ExperimentalWarning` if you would rather not see it.
- **`track` takes a function, not a promise**, so work that throws before its
  first `await` is recorded too.
- **There is no `panicked` flag.** Rust separates a returned `Err` from a panic
  and tags the second. JavaScript has one failure channel, and inventing a
  distinction would put a flag on events that had not earned it.
- **There is no `Disconnected` error.** Rust has one for a worker thread that
  died; the worker here is a queue on the event loop, and a variant nobody can
  ever catch would be worse than its absence.
- **`Retry-After` is ignored**, as it is in Rust — the backoff is already
  jittered and capped at a minute. Honouring it belongs in its own change, to
  both SDKs at once.
- **The buffer is not swept or evicted.** Like the Rust SDK, this one opens the
  outbox and drains it; the age and size trimming that `crates/core` also
  provides is only wired up in the CLI. Rows claimed by a process that died
  before releasing them are not reclaimed by the next start in either SDK.

The on-disk buffer is the same format and the same `{service_id}.db` name as the
Rust SDK's, so a service that switches from one to the other still delivers
whatever the old one had waiting.
