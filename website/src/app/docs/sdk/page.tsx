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

export const metadata = docMetadata("sdk");

export default function Page() {
  return (
    <DocsPage slug="sdk">
      <Section id="add" title="Add it">
        <P>
          Not published to crates.io yet, so depend on it from git and pin the
          tag.
        </P>
        <CodeBlock label="Cargo.toml">
          {`[dependencies]
raqeebah-sdk = { git = "https://github.com/SannanOfficial/Raqeebah", tag = "v0.1.0" }`}
        </CodeBlock>
        <P>
          Two optional features, both off by default. Neither is needed for
          runs and tracking.
        </P>
        <Refs>
          <Ref name="tracing">
            A <Mono>tracing_subscriber::Layer</Mono> that captures every event
            through it.
          </Ref>
          <Ref name="log">
            A <Mono>log::Log</Mono> implementation, for applications on the
            older facade.
          </Ref>
        </Refs>
        <P>
          The SDK brings in <Mono>tokio</Mono> only for its channels. The
          delivery machinery is blocking and runs on threads the crate owns, so
          no runtime is driven for you and it works on any executor.
        </P>
      </Section>

      <Section id="connect" title="Connect">
        <CodeBlock label="rust">
          {`use raqeebah_sdk::{Buffering, Config, Raqeebah};
use std::time::Duration;

let raqeebah = Raqeebah::connect(
    Config::new("https://logs.internal:3000", service_id, api_key)
        .buffer(Buffering::Durable("/var/lib/myapp/raqeebah".into())),
)
.await?;`}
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
          you rather than surfacing later as a rejected signature on a
          background thread your application never sees.
        </P>

        <Aside>
          <strong>Connecting opens an ambient run that never ends.</strong> Bare{" "}
          <Mono>raqeebah.log(…)</Mono> calls and both logging hooks attach to
          it, and it stays <Mono>open</Mono> for the life of the process — which
          is the honest reading, since a process that is still running has
          neither succeeded nor failed.
        </Aside>

        <P>
          <Mono>Buffering::Durable</Mono> is the default and the reason the
          design exists: unsent events wait on disk, so an outage or a crash
          delays delivery rather than losing it. There is a{" "}
          <Mono>Buffering::InMemory</Mono> for a process that genuinely may not
          write beside itself — a read-only container, a function runtime — and
          it costs that guarantee outright. Unsent events die with the process:
          not delayed, gone.
        </P>
      </Section>

      <Section id="runs" title="Record a run">
        <P>Drive it yourself when the shape of the work is not one future.</P>
        <CodeBlock label="rust">
          {`let run = raqeebah.run("nightly-report").await?;

run.log("gathering yesterday's rows").await?;
run.log_with("rows gathered", json!({ "rows": 18_204 })).await?;

run.success().await?;
// or: run.failure("the billing API refused the batch").await?;
// or: run.failure_with(reason, json!({ "status": 502 })).await?;`}
        </CodeBlock>
        <P>
          The three terminals consume the run, so there is no way to end one
          twice. Dropping a run without calling any of them leaves it{" "}
          <Mono>open</Mono>, which is a legitimate state rather than a mistake.
        </P>

        <P>Or hand a future over and let the SDK decide.</P>
        <CodeBlock label="rust">
          {`let report = raqeebah
    .track("nightly-report", async { generate_report().await })
    .await?;`}
        </CodeBlock>
        <P>
          <Mono>track</Mono> returns your future&rsquo;s own{" "}
          <Mono>Result</Mono> untouched — same type, same value. Raqeebah is
          watching the work rather than taking part in it, so a recording
          problem never becomes your failure; those go to a reporter instead. A
          panic is recorded as a failure carrying{" "}
          <Mono>{`{"panicked": true}`}</Mono> and then re-raised unchanged, so
          your program behaves exactly as it would have. That relies on
          unwinding: under <Mono>panic = &quot;abort&quot;</Mono> the process is
          gone before anything can be recorded.
        </P>
      </Section>

      <Section id="hooks" title="Capture what you already log">
        <P>
          Attached once at startup, after which every call through that logger
          is captured and tagged. Nothing at the call sites changes.
        </P>
        <CodeBlock label="rust — the tracing feature">
          {`use std::sync::Arc;
use tracing_subscriber::prelude::*;

let raqeebah = Arc::new(Raqeebah::connect(config).await?);

tracing_subscriber::registry()
    .with(tracing_subscriber::fmt::layer())   // your own output, untouched
    .with(raqeebah.tracing_layer())
    .init();`}
        </CodeBlock>
        <P>
          Fields become the event&rsquo;s metadata and{" "}
          <Mono>message</Mono> becomes its message, with{" "}
          <Mono>target</Mono> and <Mono>level</Mono> added. An event carrying no
          message at all is stored as its rendered fields rather than as an
          empty line.
        </P>
        <CodeBlock label="rust — the log feature">
          {`log::set_boxed_logger(Box::new(raqeebah.logger()))?;
log::set_max_level(log::LevelFilter::Info);`}
        </CodeBlock>
        <P>
          The <Mono>log</Mono> facade allows one logger per process, and this
          one captures rather than prints. An application that wants both should
          combine the two behind a logger of its own, or move to{" "}
          <Mono>tracing</Mono>, where layers compose by design.
        </P>
        <P>
          Both hooks take an <Mono>Arc&lt;Raqeebah&gt;</Mono>, because a
          globally installed subscriber outlives every scope and has to keep the
          connection alive. That is also why <Mono>shutdown</Mono> takes{" "}
          <Mono>&amp;self</Mono>: with a hook installed there is no moment at
          which you hold the only handle.
        </P>
      </Section>

      <Section id="shutdown" title="Flush before you exit">
        <CodeBlock label="rust">
          {`raqeebah.shutdown(Duration::from_secs(5)).await?;`}
        </CodeBlock>
        <P>
          Not optional. <Mono>Drop</Mono> cannot do it — <Mono>flush</Mono> is
          async, and blocking in <Mono>Drop</Mono> would deadlock the runtime it
          is being dropped on. What <Mono>Drop</Mono> does instead is report
          that events are being abandoned, so the omission is visible rather
          than silent.
        </P>
        <P>
          The timeout is what stops a process hanging on its way out because a
          monitoring server is down; whatever has not drained stays buffered and
          goes out at the next start. <Mono>flush</Mono> is the repeatable half
          — the sender keeps running after it — and <Mono>shutdown</Mono>{" "}
          flushes and then stops the sender. Calling it twice is harmless.
        </P>
        <P>
          It matters most with the logging hooks. They record without waiting,
          because <Mono>tracing::info!</Mono> is synchronous and cannot await a
          commit, so an event logged a moment ago may not be in the buffer yet.
        </P>
      </Section>

      <Section id="reporter" title="Where delivery problems go">
        <P>
          Nothing in the sending API reports a network problem back to the
          caller. Delivery happens on a background thread long after the call
          that produced the event returned, and a logging call is the wrong
          place to discover that a monitoring server is down. Those go to a{" "}
          <Mono>Reporter</Mono>.
        </P>
        <CodeBlock label="rust">
          {`use raqeebah_sdk::{Reporter, ServerError, Trouble};

impl Reporter for MyReporter {
    fn buffer_failed(&self, message: &str) { … }
    fn discarded(&self, e: &ServerError)   { … }
    fn evicted(&self, count: u64)          { … }
    fn failing(&self, t: Trouble, m: &str) { … }
    fn recovered(&self)                    { … }
    fn fatal(&self, e: &ServerError)       { … }
    fn flush_timeout(&self, t: Duration)   { … }
}

let config = Config::new(server, service_id, api_key)
    .reporter(Arc::new(MyReporter));`}
        </CodeBlock>
        <Refs>
          <Ref name="failing(Trouble::Throttled, …)">
            The server is metering this service. It means too fast, not wrong —
            events stay buffered and go out as the bucket refills, so a
            throttled sender is still lossless. Called once per episode, not per
            attempt, so it is safe to page on.
          </Ref>
          <Ref name="failing(Trouble::Unreachable, …)">
            The server cannot be reached. Same treatment.
          </Ref>
          <Ref name="recovered()">
            The other end of <Mono>failing</Mono>.
          </Ref>
          <Ref name="discarded(&ServerError)">
            One event the server will never accept, dropped so the queue can
            move. The alternative is one malformed event wedging everything
            behind it.
          </Ref>
          <Ref name="evicted(u64)">
            Events dropped to keep the buffer inside its age and size bounds —
            older than the server would accept, or past the row and byte
            ceilings. Not a failure; it is the buffer doing what it was built to
            do. But it costs events, so it is never silent. Lifecycle events are
            never evicted: they are the skeleton that makes a run legible.
          </Ref>
          <Ref name="fatal(&ServerError)">
            The credential was refused. Retrying cannot fix a wrong or revoked
            key, so the sender stops and the buffer is kept.
          </Ref>
          <Ref name="buffer_failed(&str)">
            The buffer itself failed — a full disk, a permissions change.
            Nothing further is recorded.
          </Ref>
        </Refs>
        <P>
          The default is <Mono>DefaultReporter</Mono>, which routes through{" "}
          <Mono>tracing</Mono> when that feature is on and stderr otherwise. If
          you install the tracing hook, filter the SDK&rsquo;s own target out of
          it — otherwise its diagnostics become events to deliver.
        </P>
      </Section>

      <Section id="errors" title="What a call can return">
        <P>
          Short on purpose: only the narrow set of things that can go wrong at
          the moment you ask.
        </P>
        <Refs>
          <Ref name="Error::Config">
            The credentials or server URL are wrong on their face, or the server
            refused them at <Mono>connect</Mono>.
          </Ref>
          <Ref name="Error::Buffer">
            The event could not be written to the buffer.
          </Ref>
          <Ref name="Error::Transport">
            <Mono>connect</Mono> could not reach the server to verify the
            credentials.
          </Ref>
          <Ref name="Error::Disconnected">
            The worker is gone — after <Mono>shutdown</Mono>, or because it
            died. An error rather than a silent no-op, because events from here
            on are lost.
          </Ref>
          <Ref name="Error::FlushTimeout { pending }">
            A flush ran out of time with events still buffered. They are still
            on disk and go out at the next start.
          </Ref>
        </Refs>
      </Section>

      <Section id="demos" title="Run the demos">
        <P>
          Five programs in <Mono>crates/sdk/examples/</Mono>. They send real
          events, so they need a running server and a registered service.
        </P>
        <CodeBlock label="shell">
          {`export RAQEEBAH_SERVER=https://logs.internal:3000
export RAQEEBAH_SERVICE_ID=…      # from the dashboard
export RAQEEBAH_API_KEY=rqb_…

cargo run -p raqeebah-sdk --example quickstart
cargo run -p raqeebah-sdk --example tracked_job
cargo run -p raqeebah-sdk --example delivery_health
cargo run -p raqeebah-sdk --example tracing_hook --features tracing
cargo run -p raqeebah-sdk --example log_hook --features log`}
        </CodeBlock>
        <Refs>
          <Ref name="quickstart">
            About thirty lines: connect, log, shut down. Start here.
          </Ref>
          <Ref name="tracked_job">
            Runs driven by hand, <Mono>track</Mono> over work that succeeds,
            fails and panics, and one run deliberately left open.
          </Ref>
          <Ref name="delivery_health">
            A custom reporter that prints every callback, plus buffering and
            flush timeouts. Stop the server while it runs to see the
            interesting half.
          </Ref>
          <Ref name="tracing_hook">
            The layer, including filtering the SDK&rsquo;s own diagnostics back
            out.
          </Ref>
          <Ref name="log_hook">The logger, and what it does not print.</Ref>
        </Refs>
        <P>
          On Node or Python instead? The{" "}
          <Link href="/docs/node" className="rq-link underline">
            Node
          </Link>{" "}
          and{" "}
          <Link href="/docs/python" className="rq-link underline">
            Python
          </Link>{" "}
          SDKs have the same surface and write the same buffer file. Writing a
          sender for some other language?{" "}
          <Link href="/docs/api" className="rq-link underline">
            The HTTP API
          </Link>{" "}
          has the signing algorithm and the ingest routes.
        </P>
      </Section>
    </DocsPage>
  );
}
