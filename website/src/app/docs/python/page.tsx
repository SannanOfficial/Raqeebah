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

export const metadata = docMetadata("python");

export default function Page() {
  return (
    <DocsPage slug="python">
      <Section id="add" title="Add it">
        <P>Not on PyPI yet, so install it from the repository.</P>
        <CodeBlock label="shell">
          {`pip install "raqeebah-sdk @ git+https://github.com/SannanOfficial/Raqeebah@v0.1.0#subdirectory=sdks/python"`}
        </CodeBlock>
        <P>
          Python 3.10 or later, and <strong>no runtime dependencies at all</strong>{" "}
          — <Mono>sqlite3</Mono>, <Mono>hmac</Mono>, <Mono>hashlib</Mono>,{" "}
          <Mono>uuid</Mono>, <Mono>http.client</Mono> and <Mono>logging</Mono> are
          the whole of it. Nothing this package needs can conflict with anything
          yours does.
        </P>
        <P>
          TLS is the interpreter&rsquo;s <Mono>ssl</Mono> module. Where that is
          OpenSSL 3.5 or later, connections use a{" "}
          <Link href="/docs/integrity#post-quantum" className="rq-link underline">
            post-quantum key exchange
          </Link>
          ;{" "}
          <Mono>python -c &quot;import ssl; print(ssl.OPENSSL_VERSION)&quot;</Mono>{" "}
          prints the version.
        </P>
        <P>
          The API is synchronous, and that is the faithful shape rather than a
          simplification. The delivery machinery this shares with the{" "}
          <Link href="/docs/cli" className="rq-link underline">
            CLI
          </Link>{" "}
          is already blocking and thread-based; Rust&rsquo;s SDK is async because
          Rust applications that want this are, and the guarantees never depended
          on it. Under <Mono>asyncio</Mono>, <Mono>log()</Mono> blocks the loop for
          one SQLite commit — the same cost as <Mono>logging</Mono> writing a line
          to a file.
        </P>
      </Section>

      <Section id="connect" title="Connect">
        <CodeBlock label="python">
          {`from raqeebah import Buffering, Config, Raqeebah

raqeebah = Raqeebah.connect(Config(
    server="https://logs.internal:3000",
    service_id=service_id,
    api_key=api_key,
    buffer=Buffering.durable("/var/lib/myapp/raqeebah"),
))`}
        </CodeBlock>
        <P>
          Configuration is passed in, never read from a file. Your application
          already has a way of holding secrets, and an SDK that went looking for a
          config file of its own would be competing with it.
        </P>
        <P>
          <Mono>connect</Mono> is a real handshake, not just construction. It
          checks the key shape locally, then calls{" "}
          <Mono>POST /services/whoami</Mono>, so a wrong key fails in front of you
          rather than surfacing later as a rejected signature on a background
          thread your application never sees.
        </P>

        <Aside>
          <strong>Connecting opens an ambient run that never ends.</strong> Bare{" "}
          <Mono>raqeebah.log(…)</Mono> calls and the logging handler attach to it,
          and it stays <Mono>open</Mono> for the life of the process — which is the
          honest reading, since a process that is still running has neither
          succeeded nor failed.
        </Aside>

        <P>
          <Mono>Buffering.durable</Mono> is the default and the reason the design
          exists: unsent events wait on disk, so an outage or a crash delays
          delivery rather than losing it. The file is{" "}
          <Mono>{`{service_id}.db`}</Mono>, in the same format the{" "}
          <Link href="/docs/sdk" className="rq-link underline">
            Rust
          </Link>{" "}
          and{" "}
          <Link href="/docs/node" className="rq-link underline">
            Node
          </Link>{" "}
          SDKs write — a service that moves between any two of them still delivers
          whatever the previous one had waiting. There is a{" "}
          <Mono>Buffering.in_memory()</Mono> for a process that genuinely may not
          write beside itself — a read-only container, a function runtime — and it
          costs that guarantee outright. Unsent events die with the process: not
          delayed, gone.
        </P>
      </Section>

      <Section id="runs" title="Record a run">
        <P>Drive it yourself when the shape of the work is not one function.</P>
        <CodeBlock label="python">
          {`run = raqeebah.run("nightly-report")

run.log("gathering yesterday's rows")
run.log_with("rows gathered", {"rows": 18_204})

run.success()
# or: run.failure("the billing API refused the batch")
# or: run.failure_with(reason, {"status": 502})`}
        </CodeBlock>
        <P>
          A run refuses a second terminal event, so there is no way to end one
          twice. Letting a run go out of scope without ending it leaves it{" "}
          <Mono>open</Mono>, which is a legitimate state rather than a mistake.
        </P>

        <P>
          Or hand the work over and let the SDK decide. <Mono>track</Mono> is one
          thing with two spellings, and both end the run for you.
        </P>
        <CodeBlock label="python">
          {`@raqeebah.track("nightly-report")
def generate_report():
    ...

with raqeebah.track("nightly-report") as run:
    run.log("gathering yesterday's rows")`}
        </CodeBlock>
        <P>
          The value passes through untouched and an exception is recorded and
          re-raised unchanged. Raqeebah is watching the work rather than taking
          part in it, so a recording problem never becomes your failure; those go
          to a reporter instead.
        </P>

        <Aside>
          <strong>
            Decorating an <Mono>async def</Mono> raises, on purpose.
          </strong>{" "}
          Calling one returns a coroutine immediately, so the run would be
          recorded as a success before the work had started. Use{" "}
          <Mono>with raqeebah.track(…)</Mono> inside the coroutine instead.
        </Aside>
      </Section>

      <Section id="hook" title="Capture what you already log">
        <P>
          Attached once at startup, after which every record through that logger
          is captured and tagged. Nothing at the call sites changes.
        </P>
        <CodeBlock label="python">
          {`import logging
from raqeebah.logging import RaqeebahHandler

logger = logging.getLogger("billing")
logger.addHandler(logging.StreamHandler())      # your own output, untouched
logger.addHandler(RaqeebahHandler(raqeebah))`}
        </CodeBlock>
        <P>
          The message becomes the event&rsquo;s message; <Mono>level</Mono>,{" "}
          <Mono>logger</Mono>, <Mono>module</Mono>, <Mono>line</Mono>,{" "}
          <Mono>function</Mono> and anything passed as <Mono>extra=</Mono> become
          its metadata. A record logged with <Mono>exc_info</Mono> has its
          traceback appended to the message, so an ordinary message search finds
          the failure it describes.
        </P>
        <P>
          It is a handler, so it composes beside your existing ones rather than
          replacing them, and filtering stays <Mono>logging</Mono>&rsquo;s own job
          — this one never disagrees with what the rest of the process thinks the
          level is.
        </P>

        <Aside>
          <strong>
            It drops records from the <Mono>raqeebah</Mono> logger, and that is
            load-bearing.
          </strong>{" "}
          The default reporter writes delivery trouble through the same{" "}
          <Mono>logging</Mono> facade. Without the exclusion, a server being down
          would produce a warning, the handler would turn that warning into an
          event, and the event would be queued for the server that is down — each
          failed attempt producing another.
        </Aside>
      </Section>

      <Section id="shutdown" title="Flush before you exit">
        <CodeBlock label="python">{`raqeebah.shutdown(5.0)`}</CodeBlock>
        <P>
          Not optional. An <Mono>atexit</Mono> handler cannot do it: draining is a
          network wait, and by the time <Mono>atexit</Mono> runs there is no time
          left to spend on one. What the SDK does there instead is report that
          events are being abandoned, so the omission is visible rather than
          silent.
        </P>
        <P>
          Timeouts are seconds, as a float, because that is what{" "}
          <Mono>time.sleep</Mono> and <Mono>Thread.join</Mono> take. The bound is
          twice the timeout in the worst case: that long for the buffer to drain,
          then that long again for the sender thread to stop. Whatever has not
          drained stays buffered and goes out at the next start.{" "}
          <Mono>flush</Mono> is the repeatable half — the sender keeps running
          after it — and calling <Mono>shutdown</Mono> twice is harmless.
        </P>
        <P>
          It matters most with the logging handler. It records without waiting,
          because <Mono>Handler.emit</Mono> is called from wherever the logging
          statement was and must not block the application to store a line.
        </P>
      </Section>

      <Section id="reporter" title="Where delivery problems go">
        <P>
          Nothing in the sending API reports a network problem back to the caller.
          Delivery happens on a background thread long after the call that produced
          the event returned, and a logging call is the wrong place to discover
          that a monitoring server is down. Those go to a <Mono>Reporter</Mono>,
          which is a Protocol — any object with the six methods will do, with no
          base class to inherit.
        </P>
        <CodeBlock label="python">
          {`from raqeebah import ServerError, Trouble

class MyReporter:
    def buffer_failed(self, message: str): ...
    def discarded(self, error: ServerError): ...
    def evicted(self, count: int): ...
    def failing(self, trouble: Trouble, message: str): ...
    def recovered(self): ...
    def fatal(self, error: ServerError): ...
    def flush_timeout(self, timeout: float): ...

Raqeebah.connect(Config(server, service_id, api_key, reporter=MyReporter()))`}
        </CodeBlock>
        <Refs>
          <Ref name="failing(Trouble.THROTTLED, …)">
            The server is metering this service. It means too fast, not wrong —
            events stay buffered and go out as the bucket refills, so a throttled
            sender is still lossless. Called once per episode, not per attempt, so
            it is safe to page on.
          </Ref>
          <Ref name="failing(Trouble.UNREACHABLE, …)">
            The server cannot be reached. Same treatment.
          </Ref>
          <Ref name="recovered()">
            The other end of <Mono>failing</Mono>.
          </Ref>
          <Ref name="discarded(ServerError)">
            One event the server will never accept, dropped so the queue can move.
            The alternative is one malformed event wedging everything behind it.
          </Ref>
          <Ref name="evicted(int)">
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
          <Ref name="buffer_failed(str)">
            The buffer itself failed — a full disk, a permissions change. Nothing
            further is recorded.
          </Ref>
        </Refs>
        <P>
          The default routes through the standard library&rsquo;s{" "}
          <Mono>logging</Mono>, on the <Mono>raqeebah</Mono> logger. That is the
          ambient facade an application&rsquo;s other operational messages already
          travel through, which is the same choice Rust&rsquo;s default makes with{" "}
          <Mono>tracing</Mono> — and the reason the handler above refuses records
          from it.
        </P>
        <P>
          A reporter missing one of the six is refused at{" "}
          <Mono>connect</Mono> rather than at the moment the sender tries to call
          it. <Mono>Reporter</Mono> is a Protocol, so Python cannot catch that at
          import the way Rust and Node catch it at compile time — and an
          <Mono>AttributeError</Mono> raised on a background thread during an
          outage is the worst possible moment to learn of it.
        </P>
      </Section>

      <Section id="errors" title="What a call can raise">
        <P>
          Every one of these is a <Mono>RaqeebahError</Mono>, so a caller who does
          not want to enumerate the cases can catch that. Short on purpose: only
          the narrow set of things that can go wrong at the moment you ask.
        </P>
        <Refs>
          <Ref name="ConfigError">
            The credentials or server URL are wrong on their face, or the server
            refused them at <Mono>connect</Mono>.
          </Ref>
          <Ref name="BufferFailure">
            The event could not be written to the buffer. Named for the builtin{" "}
            <Mono>BufferError</Mono> it deliberately does not shadow.
          </Ref>
          <Ref name="TransportError">
            <Mono>connect</Mono> could not reach the server to verify the
            credentials.
          </Ref>
          <Ref name="FlushTimeout">
            A flush ran out of time with events still buffered; it carries{" "}
            <Mono>pending</Mono>. They are still on disk and go out at the next
            start.
          </Ref>
        </Refs>
      </Section>

      <Section id="differences" title="Where it differs from Rust">
        <P>
          Everything above behaves the same in all three SDKs. These are the places
          the language forced a choice.
        </P>
        <Refs>
          <Ref name="No ingest worker">
            Rust runs a worker thread so a blocking commit never lands on an async
            executor. There is no executor here, so a producer commits on its own
            thread — which is what the CLI does. <Mono>log()</Mono> returning once
            the event is committed is then a plain fact rather than a promise to
            keep.
          </Ref>
          <Ref name="No panicked flag">
            Rust separates a returned <Mono>Err</Mono> from a panic and tags the
            second. Python has one failure channel, and inventing a distinction
            would put a flag on events that had not earned it.
          </Ref>
          <Ref name="No Disconnected error">
            Rust has one for a worker thread that died. There is no worker here to
            die.
          </Ref>
          <Ref name="Timeouts are seconds">
            Which is what every Python API takes.
          </Ref>
        </Refs>
        <P>
          What does not differ is the wire. All three derive the same HMAC key from
          the API key, sign the same message and send the same headers — held there
          by a frozen test vector that every one of their test suites and{" "}
          <Link href="/docs/api" className="rq-link underline">
            the API reference
          </Link>{" "}
          pin to the same value.
        </P>
      </Section>

      <Section id="demos" title="Run the demos">
        <P>
          Four programs in <Mono>sdks/python/examples/</Mono>. They send real
          events, so they need a running server and a registered service. Four
          rather than five: the other two SDKs each have two hook demos because
          they have two logging facades, and Python has one.
        </P>
        <CodeBlock label="shell">
          {`export RAQEEBAH_SERVER=https://logs.internal:3000
export RAQEEBAH_SERVICE_ID=…      # from the dashboard
export RAQEEBAH_API_KEY=rqb_…

python examples/quickstart.py
python examples/tracked_job.py
python examples/delivery_health.py
python examples/logging_hook.py`}
        </CodeBlock>
        <Refs>
          <Ref name="quickstart">
            About thirty lines: connect, log, shut down. Start here.
          </Ref>
          <Ref name="tracked_job">
            Runs driven by hand, <Mono>track</Mono> in both spellings over work
            that returns and work that raises, and one run deliberately left open.
          </Ref>
          <Ref name="delivery_health">
            A custom reporter that prints every callback, plus buffering and flush
            timeouts. Stop the server while it runs to see the interesting half.
          </Ref>
          <Ref name="logging_hook">
            The handler, beside an untouched <Mono>StreamHandler</Mono>.
          </Ref>
        </Refs>
      </Section>
    </DocsPage>
  );
}
