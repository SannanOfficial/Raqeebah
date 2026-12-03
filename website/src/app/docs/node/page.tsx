import Link from "next/link";

import DocsPage from "@/components/docs/DocsPage";
import {
  Aside,
  CodeBlock,
  Mono,
  P,
  Ref,
  Refs,
  Section,
} from "@/components/Prose";
import { docMetadata } from "@/lib/docs";

export const metadata = docMetadata("node");

export default function Page() {
  return (
    <DocsPage slug="node">
      <Section id="add" title="Add it">
        <P>
          Not on npm yet, so build it from the repository and depend on the
          directory.
        </P>
        <CodeBlock label="shell">
          {`git clone https://github.com/SannanOfficial/Raqeebah
cd Raqeebah/sdks/node && npm ci && npm run build

# then, from your project
npm install /path/to/Raqeebah/sdks/node`}
        </CodeBlock>
        <P>
          Node 22.5 or later, because the durable buffer is{" "}
          <Mono>node:sqlite</Mono>. On 22.5 to 23.3 that builtin is behind{" "}
          <Mono>--experimental-sqlite</Mono>; from 23.4 it needs no flag. There
          are no runtime dependencies at all — <Mono>node:crypto</Mono>,{" "}
          <Mono>node:sqlite</Mono> and the global <Mono>fetch</Mono> are the
          whole of it. The package ships both ESM and CommonJS.
        </P>
        <P>
          TLS is Node&rsquo;s own. Where Node is built on OpenSSL 3.5 or later,
          connections use a{" "}
          <Link href="/docs/integrity#post-quantum" className="rq-link underline">
            post-quantum key exchange
          </Link>
          ; <Mono>node -p process.versions.openssl</Mono> prints the version.
        </P>
        <P>
          Two subpath imports carry the logging hooks, which is what the Rust
          crate&rsquo;s optional features do there. Neither is needed for runs
          and tracking, and importing the package pulls in neither.
        </P>
        <Refs>
          <Ref name="@raqeebah/sdk/pino">
            A destination stream for <Mono>pino.multistream</Mono>, capturing
            every record through it. No dependency of its own.
          </Ref>
          <Ref name="@raqeebah/sdk/winston">
            A transport, capturing every record through it. Needs{" "}
            <Mono>winston-transport</Mono>, declared as an optional peer
            dependency.
          </Ref>
        </Refs>

        <Aside>
          <strong>
            Opening a buffer prints one <Mono>ExperimentalWarning</Mono>.
          </strong>{" "}
          It comes from <Mono>node:sqlite</Mono> itself, and it cannot be
          silenced without silencing every warning in your process — which is not
          a library&rsquo;s call to make. Run Node with{" "}
          <Mono>--disable-warning=ExperimentalWarning</Mono> if you would rather
          not see it.
        </Aside>
      </Section>

      <Section id="connect" title="Connect">
        <CodeBlock label="typescript">
          {`import { Raqeebah } from "@raqeebah/sdk";

const raqeebah = await Raqeebah.connect({
  server: "https://logs.internal:3000",
  serviceId,
  apiKey,
  buffer: { kind: "durable", dir: "/var/lib/myapp/raqeebah" },
});`}
        </CodeBlock>
        <P>
          Configuration is passed in, never read from a file. Your application
          already has a way of holding secrets, and an SDK that went looking for
          a config file of its own would be competing with it.
        </P>
        <P>
          <Mono>connect</Mono> is a real handshake, not just construction. It
          checks the key shape locally, then calls{" "}
          <Mono>POST /services/whoami</Mono>, so a wrong key fails in front of
          you rather than surfacing later as a rejected signature on a background
          loop your application never sees.
        </P>

        <Aside>
          <strong>Connecting opens an ambient run that never ends.</strong> Bare{" "}
          <Mono>raqeebah.log(…)</Mono> calls and both logging hooks attach to it,
          and it stays <Mono>open</Mono> for the life of the process — which is
          the honest reading, since a process that is still running has neither
          succeeded nor failed.
        </Aside>

        <P>
          Durable buffering is the default and the reason the design exists:
          unsent events wait on disk, so an outage or a crash delays delivery
          rather than losing it. The file is{" "}
          <Mono>{`{service_id}.db`}</Mono> inside the directory you name, in the
          same format the{" "}
          <Link href="/docs/sdk" className="rq-link underline">
            Rust SDK
          </Link>{" "}
          writes — a service that moves between the two still delivers whatever
          the other had waiting. There is a{" "}
          <Mono>{`{ kind: "inMemory" }`}</Mono> for a process that genuinely may
          not write beside itself — a read-only container, a function runtime —
          and it costs that guarantee outright. Unsent events die with the
          process: not delayed, gone.
        </P>
      </Section>

      <Section id="runs" title="Record a run">
        <P>Drive it yourself when the shape of the work is not one function.</P>
        <CodeBlock label="typescript">
          {`const run = await raqeebah.run("nightly-report");

await run.log("gathering yesterday's rows");
await run.logWith("rows gathered", { rows: 18_204 });

await run.success();
// or: await run.failure("the billing API refused the batch");
// or: await run.failureWith(reason, { status: 502 });`}
        </CodeBlock>
        <P>
          A run refuses a second terminal event, so there is no way to end one
          twice. Letting a run go out of scope without ending it leaves it{" "}
          <Mono>open</Mono>, which is a legitimate state rather than a mistake.
        </P>

        <P>Or hand the work over and let the SDK decide.</P>
        <CodeBlock label="typescript">
          {`const report = await raqeebah.track("nightly-report", () => generateReport());`}
        </CodeBlock>
        <P>
          <Mono>track</Mono> returns your work&rsquo;s own value untouched and
          rethrows what it threw, unchanged. Raqeebah is watching the work rather
          than taking part in it, so a recording problem never becomes your
          failure; those go to a reporter instead. It takes a function rather
          than a promise so that work throwing before its first <Mono>await</Mono>{" "}
          is recorded too — the case a promise argument cannot see, because the
          throw would happen before the promise existed.
        </P>
      </Section>

      <Section id="hooks" title="Capture what you already log">
        <P>
          Attached once at startup, after which every record through that logger
          is captured and tagged. Nothing at the call sites changes. Both hooks
          compose beside your existing output rather than replacing it, and both
          attach to the ambient run.
        </P>
        <CodeBlock label="typescript — pino">
          {`import pino from "pino";
import { pinoStream } from "@raqeebah/sdk/pino";

const logger = pino(
  pino.multistream([
    { stream: process.stdout },          // your own output, untouched
    { stream: pinoStream(raqeebah) },
  ]),
);`}
        </CodeBlock>
        <P>
          Fields become the event&rsquo;s metadata and <Mono>msg</Mono> becomes
          its message, with pino&rsquo;s numeric <Mono>level</Mono> stored as its
          label. A record carrying no message at all is stored as its rendered
          fields rather than as an empty line.
        </P>
        <CodeBlock label="typescript — winston">
          {`import winston from "winston";
import { RaqeebahTransport } from "@raqeebah/sdk/winston";

const logger = winston.createLogger({
  transports: [
    new winston.transports.Console(),
    new RaqeebahTransport(raqeebah, { level: "info" }),
  ],
});`}
        </CodeBlock>
        <P>
          Filtering stays winston&rsquo;s own job, so this transport never
          disagrees with what the rest of the process thinks the level is.
        </P>

        <Aside>
          <strong>Point a hook at your own output only.</strong> An unfiltered
          hook captures every library in the process, and delivering those
          records emits more of them. The trap that survives in Node is stderr:
          the default reporter writes delivery trouble there, so an application
          piping its stderr into its logger would queue a warning about the
          server being down for the server that is down.
        </Aside>
      </Section>

      <Section id="shutdown" title="Flush before you exit">
        <CodeBlock label="typescript">
          {`await raqeebah.shutdown(5_000);`}
        </CodeBlock>
        <P>
          Not optional. Node&rsquo;s <Mono>exit</Mono> event is synchronous and
          runs after the loop has stopped, so it cannot drain. What the SDK does
          there instead is report that events are being abandoned, so the
          omission is visible rather than silent.
        </P>
        <P>
          The timeout is what stops a process hanging on its way out because a
          monitoring server is down; whatever has not drained stays buffered and
          goes out at the next start. <Mono>flush</Mono> is the repeatable half —
          the sender keeps running after it — and <Mono>shutdown</Mono> flushes
          and then stops the sender. Calling it twice is harmless. The bound is
          twice the timeout in the worst case: that long for the buffer to drain,
          then that long again for the sender to stop.
        </P>
        <P>
          It matters most with the logging hooks. They record without waiting,
          because a stream&rsquo;s <Mono>write</Mono> and a transport&rsquo;s{" "}
          <Mono>log</Mono> are synchronous and cannot await a commit, so a line
          logged a moment ago may not be in the buffer yet.
        </P>
      </Section>

      <Section id="reporter" title="Where delivery problems go">
        <P>
          Nothing in the sending API reports a network problem back to the
          caller. Delivery happens on a background loop long after the call that
          produced the event resolved, and a logging call is the wrong place to
          discover that a monitoring server is down. Those go to a{" "}
          <Mono>Reporter</Mono>.
        </P>
        <CodeBlock label="typescript">
          {`import type { Reporter, ServerError, Trouble } from "@raqeebah/sdk";

class MyReporter implements Reporter {
  bufferFailed(message: string) { … }
  discarded(error: ServerError) { … }
  evicted(count: number) { … }
  failing(trouble: Trouble, message: string) { … }
  recovered() { … }
  fatal(error: ServerError) { … }
  flushTimeout(timeoutMs: number) { … }
}

await Raqeebah.connect({ server, serviceId, apiKey, reporter: new MyReporter() });`}
        </CodeBlock>
        <Refs>
          <Ref name={`failing("throttled", …)`}>
            The server is metering this service. It means too fast, not wrong —
            events stay buffered and go out as the bucket refills, so a throttled
            sender is still lossless. Called once per episode, not per attempt,
            so it is safe to page on.
          </Ref>
          <Ref name={`failing("unreachable", …)`}>
            The server cannot be reached. Same treatment.
          </Ref>
          <Ref name="recovered()">
            The other end of <Mono>failing</Mono>.
          </Ref>
          <Ref name="discarded(ServerError)">
            One event the server will never accept, dropped so the queue can
            move. The alternative is one malformed event wedging everything
            behind it.
          </Ref>
          <Ref name="evicted(number)">
            Events dropped to keep the buffer inside its age and size bounds —
            older than the server would accept, or past the row and byte
            ceilings. Not a failure; it is the buffer doing what it was built to
            do. But it costs events, so it is never silent. Lifecycle events are
            never evicted: they are the skeleton that makes a run legible.
          </Ref>
          <Ref name="fatal(ServerError)">
            The credential was refused. Retrying cannot fix a wrong or revoked
            key, so the sender stops and the buffer is kept.
          </Ref>
          <Ref name="bufferFailed(string)">
            The buffer itself failed — a full disk, a permissions change. Nothing
            further is recorded.
          </Ref>
        </Refs>
        <P>
          The default writes to stderr. Rude for a library, and deliberately so:
          the alternative is silence, and a service that has quietly stopped
          being monitored is worse than one that printed a line about it.
        </P>
      </Section>

      <Section id="errors" title="What a call can throw">
        <P>
          One error type, <Mono>RaqeebahError</Mono>, carrying a{" "}
          <Mono>kind</Mono>. Short on purpose: only the narrow set of things that
          can go wrong at the moment you ask.
        </P>
        <Refs>
          <Ref name="config">
            The credentials or server URL are wrong on their face, or the server
            refused them at <Mono>connect</Mono>.
          </Ref>
          <Ref name="buffer">
            The event could not be written to the buffer.
          </Ref>
          <Ref name="transport">
            <Mono>connect</Mono> could not reach the server to verify the
            credentials.
          </Ref>
          <Ref name="flush_timeout">
            A flush ran out of time with events still buffered; the error carries{" "}
            <Mono>pending</Mono>. They are still on disk and go out at the next
            start.
          </Ref>
        </Refs>
      </Section>

      <Section id="differences" title="Where it differs from Rust">
        <P>
          Everything above behaves the same in all three SDKs — Rust, this one,
          and{" "}
          <Link href="/docs/python" className="rq-link underline">
            Python
          </Link>
          . These are the places the language forced a choice.
        </P>
        <Refs>
          <Ref name="No panicked flag">
            Rust separates a returned <Mono>Err</Mono> from a panic and tags the
            second. JavaScript has one failure channel, and inventing a
            distinction would put a flag on events that had not earned it.
          </Ref>
          <Ref name="No Disconnected error">
            Rust has one for a worker thread that died. The worker here is a
            queue on the event loop, and an error nobody can ever catch would be
            worse than its absence.
          </Ref>
          <Ref name="track takes a function">
            So that a synchronous throw is recorded too.
          </Ref>
          <Ref name="Timeouts are milliseconds">
            Which is what every Node API takes.
          </Ref>
        </Refs>
        <P>
          What does not differ is the wire. Both clients derive the same HMAC key
          from the API key, sign the same message, and send the same headers —
          held there by a frozen test vector that both test suites and{" "}
          <Link href="/docs/api" className="rq-link underline">
            the API reference
          </Link>{" "}
          pin to the same value.
        </P>
      </Section>

      <Section id="demos" title="Run the demos">
        <P>
          Five programs in <Mono>sdks/node/examples/</Mono>, one for one with the
          Rust SDK&rsquo;s. They send real events, so they need a running server
          and a registered service.
        </P>
        <CodeBlock label="shell">
          {`export RAQEEBAH_SERVER=https://logs.internal:3000
export RAQEEBAH_SERVICE_ID=…      # from the dashboard
export RAQEEBAH_API_KEY=rqb_…

node examples/quickstart.ts
node examples/tracked-job.ts
node examples/delivery-health.ts
node examples/pino-hook.ts
node examples/winston-hook.ts`}
        </CodeBlock>
        <Refs>
          <Ref name="quickstart">
            About thirty lines: connect, log, shut down. Start here.
          </Ref>
          <Ref name="tracked-job">
            Runs driven by hand, <Mono>track</Mono> over work that returns,
            rejects and throws, and one run deliberately left open.
          </Ref>
          <Ref name="delivery-health">
            A custom reporter that prints every callback, plus buffering and
            flush timeouts. Stop the server while it runs to see the interesting
            half.
          </Ref>
          <Ref name="pino-hook">
            The destination stream, beside an untouched <Mono>stdout</Mono>.
          </Ref>
          <Ref name="winston-hook">
            The transport, beside an untouched console.
          </Ref>
        </Refs>
      </Section>
    </DocsPage>
  );
}
