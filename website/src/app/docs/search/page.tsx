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

export const metadata = docMetadata("search");

export default function Page() {
  return (
    <DocsPage slug="search">
      <Section id="start" title="Start with the message">
        <P>
          Messages are indexed for full-text search. Three characters minimum,
          matched as words rather than as a substring.
        </P>
        <CodeBlock label="http">
          {`GET /events?search=timeout`}
        </CodeBlock>
        <P>
          Word matching is what you want almost always — it stems, so{" "}
          <Mono>timeout</Mono> finds <Mono>timeouts</Mono>, and it ignores
          punctuation. What it will not do is find a fragment inside a longer
          token, which is the next step.
        </P>
      </Section>

      <Section id="narrow" title="Then narrow it">
        <P>
          Filters combine. Every one of these can be added to any query above.
        </P>
        <CodeBlock label="http">
          {`GET /events
      ?search=timeout
      &status=failure
      &service_id=0f5c…
      &from=2026-08-13T00:00:00Z
      &to=2026-08-14T00:00:00Z`}
        </CodeBlock>
        <P>
          Metadata is where the narrowing actually pays off, because it is
          whatever your own services attach — host, region, customer, job name,
          exit code. It is indexed as JSON, so this is a structured lookup
          rather than a text scan.
        </P>
        <CodeBlock label="http">
          {`GET /events?metadata={"region":"eu-west-1","retries":3}`}
        </CodeBlock>
        <Aside>
          <strong>A search filters the view and nothing else.</strong> It never
          changes what was stored, and it never changes whether a chain
          verifies. If a query hides half a run, the run is still whole.
        </Aside>
      </Section>

      <Section id="params" title="Every filter">
        <Refs>
          <Ref name="search" meta="3 characters minimum">
            Full-text over the message, stemmed and word-matched.
          </Ref>
          <Ref name="contains" meta="needs pg_trgm">
            Substring match, for finding a fragment inside a longer token — an
            id, a path, a stack frame. Available only if the extension was
            created; ask <Mono>GET /capabilities</Mono> rather than guessing.
          </Ref>
          <Ref name="metadata" meta="json object">
            Structured match against the metadata your services attached.
          </Ref>
          <Ref name="fields" meta="message · metadata · run_id · id">
            Search one term across several columns at once, rather than knowing
            in advance which one holds it.
          </Ref>
          <Ref name="mode" meta="words (default) · substring">
            How the term is matched.
          </Ref>
          <Ref name="status, status_not" meta="repeatable">
            Include or exclude by status. <Mono>status_not=log</Mono> is the
            quick way to see only lifecycle events.
          </Ref>
          <Ref name="service_id, service_id_not" meta="repeatable">
            Include or exclude services.
          </Ref>
          <Ref name="from, to" meta="rfc 3339">
            The window. With neither, the last 30 days.
          </Ref>
          <Ref name="time_source" meta="sender (default) · received">
            Whether the window and the ordering use the sender&rsquo;s
            timestamp or the moment the server stored it. They differ whenever
            delivery was delayed — a buffered outage is exactly when this
            matters.
          </Ref>
          <Ref name="limit" meta="100 default, 500 maximum">
            Page size.
          </Ref>
          <Ref name="cursor" meta="opaque">
            From the previous response. Do not construct one; it encodes both a
            timestamp and an id so that events sharing a timestamp cannot be
            skipped or repeated across a page boundary.
          </Ref>
        </Refs>
      </Section>

      <Section id="similar" title="Searching by meaning">
        <P>
          Off by default, and <strong>experimental</strong>. When it is on, the
          server embeds every stored message and can find events that mean the
          same thing rather than events that share words — either from an
          existing event or from free text. Embedding happens in process;
          nothing is sent anywhere.
        </P>
        <CodeBlock label="http">
          {`POST /events/similar
{ "like_event_id": "…" }      — or —      { "text": "connection reset by peer" }`}
        </CodeBlock>
        <P>
          Matches come back with a cosine <Mono>distance</Mono>: 0 is
          identical, 2 is opposite. Deliberately not called a score, because a
          number that looks like a percentage invites being read as confidence,
          and it is not one.
        </P>
        <P>
          The response also carries honest coverage counters —{" "}
          <Mono>eligible</Mono>, <Mono>embedded</Mono>, <Mono>pending</Mono>{" "}
          and <Mono>quarantined</Mono> — so a thin result set can be read as
          &ldquo;still catching up&rdquo; rather than &ldquo;nothing like
          this&rdquo;.
        </P>

        <Aside>
          <strong>It is expensive.</strong> Every message is embedded on the
          same CPU that serves ingest. Leave it off on a busy server.
        </Aside>

        <P>To turn it on:</P>
        <Refs>
          <Ref name="1" meta="extension">
            <Mono>CREATE EXTENSION vector;</Mono> as a superuser. The server
            does not do this itself, for the same reason it does not apply
            migrations.
          </Ref>
          <Ref name="2" meta="model">
            Point <Mono>EMBEDDING_MODEL_PATH</Mono> at a directory holding{" "}
            <Mono>config.json</Mono>, <Mono>tokenizer.json</Mono> and{" "}
            <Mono>model.safetensors</Mono>. potion-base-8M is a good default at
            about 30 MB.
          </Ref>
          <Ref name="3" meta="flag">
            Set <Mono>ENABLE_VECTOR=true</Mono>. Without a model path the
            feature stays off whatever this says.{" "}
            <Link href="/docs/server" className="rq-link underline">
              The settings
            </Link>
            .
          </Ref>
        </Refs>

        <P>
          <strong>Only events recorded after it is switched on are
          searchable.</strong>{" "}
          There is no backfill. From that point coverage is guaranteed rather
          than best-effort: every event carrying a message is queued for
          embedding in the same transaction that stores the event, so a crash,
          a restart or an outage delays embedding rather than skipping it.
        </P>
        <P>
          Three things to know before you operate it. Long messages are embedded
          from roughly their first 2 KB. On upgrade, stop the old server before
          starting the new one — a previous binary still serving ingest writes
          no queue rows. And changing model means dropping{" "}
          <Mono>event_embeddings</Mono> and <Mono>embedding_epoch</Mono>{" "}
          together: dropping the table alone leaves a stale enabled-from date,
          and the server then treats uncovered history as covered. A redacted
          event has no embedding and cannot acquire one.
        </P>
      </Section>
    </DocsPage>
  );
}
