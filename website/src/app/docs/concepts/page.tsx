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

export const metadata = docMetadata("concepts");

export default function Page() {
  return (
    <DocsPage slug="concepts">
      <Section id="model" title="Two ideas">
        <P>
          An <strong>event</strong> is one thing that happened: a line of
          output, or a moment in a lifecycle. A <strong>run</strong> is one
          execution, and every event belongs to one. That is the whole model.
        </P>
        <P>
          A run is identified by a UUID, not by a name. Two machines starting a
          job called <Mono>nightly-report</Mono> at the same second are two
          runs, and nothing has to be coordinated between them for that to be
          true. A readable name travels in the metadata of the run&rsquo;s first
          event, where it is searchable.
        </P>
      </Section>

      <Section id="statuses" title="The five statuses">
        <Refs>
          <Ref name="init">
            The run started. Written once, at the beginning.
          </Ref>
          <Ref name="log">
            Ordinary output. Almost every event is one of these.
          </Ref>
          <Ref name="success">
            The run finished and did what it was supposed to. Only something
            that knows what it was measuring may assert this.
          </Ref>
          <Ref name="failure">
            The run finished and did not. Carries a reason in the
            event&rsquo;s message, so an ordinary message search finds it.
          </Ref>
          <Ref name="finished">
            The run ended, and whoever reported it does not know whether that
            was good news.
          </Ref>
        </Refs>

        <Aside>
          <strong>Why <Mono>finished</Mono> exists.</strong> A wrapper watching
          from outside only ever learns an exit code, and an exit code means
          different things to different programs — <Mono>grep</Mono> exits 1
          when it matched nothing, which is not a failure. So{" "}
          <Mono>raqeebah run</Mono> reports <Mono>finished</Mono> and puts the
          code in the event&rsquo;s metadata rather than inventing an outcome.
          An SDK is called from inside the work and knows better, so it asserts{" "}
          <Mono>success</Mono> or <Mono>failure</Mono> outright.
        </Aside>
      </Section>

      <Section id="outcome" title="A run’s outcome is derived, not stored">
        <P>
          Nothing writes a status onto the run itself. The outcome is computed
          from the events when you ask for it:
        </P>
        <CodeBlock label="how the server rolls a run up">
          {`CASE WHEN bool_or(status = 'failure')  THEN 'failed'
     WHEN bool_or(status = 'finished') THEN 'finished'
     WHEN bool_or(status = 'success')  THEN 'succeeded'
     ELSE 'open' END`}
        </CodeBlock>
        <P>
          Two consequences worth knowing. A failure anywhere in a run makes the
          whole run failed, whatever came after it. And a run with no terminal
          event is <Mono>open</Mono> — not missing, not pending, and not
          assumed to have succeeded.
        </P>
        <P>
          <Mono>open</Mono> is a real answer, and often the right one. A process
          that is still running has neither succeeded nor failed. The SDK opens
          an <em>ambient</em> run at connect time and never ends it, for exactly
          this reason: while the process lives, its own run is open.
        </P>
        <P>
          The schema enforces one lifecycle event per run, so a run cannot both
          succeed and fail, and a retried send cannot record a second ending.
        </P>
      </Section>

      <Section id="event" title="What a stored event carries">
        <P>
          A sender supplies the first six fields. The server derives the rest as
          it writes.
        </P>
        <Refs>
          <Ref name="run_id" meta="from the sender">
            Which run this belongs to.
          </Ref>
          <Ref name="status" meta="from the sender">
            One of the five above. Anything else is rejected.
          </Ref>
          <Ref name="message" meta="from the sender, optional">
            The text. Up to 1 MiB; longer messages are truncated before they are
            buffered rather than being refused on arrival.
          </Ref>
          <Ref name="metadata" meta="from the sender">
            Arbitrary JSON, indexed for structured queries. Where the exit code,
            the run name, the host, the customer or anything else you tag
            lives.
          </Ref>
          <Ref name="timestamp" meta="from the sender">
            When it happened, according to the sender. Accepted up to 24 hours
            into the future and 90 days into the past.
          </Ref>
          <Ref name="idempotency_key" meta="from the sender">
            A per-run counter namespaced by front end — <Mono>cli.7</Mono>,{" "}
            <Mono>sdk.7</Mono> — so a retry after an uncertain response is
            stored once rather than twice.
          </Ref>
          <Ref name="created_at" meta="derived">
            When the server received it. Search can order by either this or the
            sender&rsquo;s timestamp; they differ whenever delivery was
            delayed.
          </Ref>
          <Ref name="sequence_number" meta="derived">
            This event&rsquo;s position in its service&rsquo;s chain.
          </Ref>
          <Ref name="content_hash, content_salt" meta="derived">
            A salted hash of the content. The salt is what makes redaction
            meaningful later.
          </Ref>
          <Ref name="chain_hash" meta="derived">
            Derived from the event before it, which is what makes the register
            tamper-evident.{" "}
            <Link href="/docs/integrity" className="rq-link underline">
              How that is verified
            </Link>
            .
          </Ref>
        </Refs>
      </Section>

      <Section id="delivery" title="What arriving actually means">
        <P>
          Every collection point writes an event to a local SQLite buffer before
          it tries to send it, and clears it only once the server has confirmed
          it. So an outage or a crash delays delivery rather than losing it —
          and a call that records an event returns when it is buffered, not when
          it is delivered.
        </P>
        <P>
          That is why events can arrive out of order relative to their
          timestamps, and why a <Mono>created_at</Mono> can be much later than
          the <Mono>timestamp</Mono> beside it. It is also why nothing in the
          sending API reports a network problem back to the caller: the delivery
          happens later, on another thread, and a logging call is the wrong
          place to learn that a monitoring server is down. Those problems go to
          a reporter instead.
        </P>
        <P>
          Batches are capped at 1000 events server-side, and request bodies at 2
          MiB for ingest. Ingest is metered per service — 1000 events a second
          sustained with a 20,000-event burst by default — and a service past
          that is answered <Mono>429</Mono> with a <Mono>Retry-After</Mono>,
          which is retryable: the events stay buffered and go out as the bucket
          refills. The SDKs wait exactly as long as it asks rather than guessing,
          so a throttled sender is still lossless and is not asked twice.
        </P>
      </Section>
    </DocsPage>
  );
}
