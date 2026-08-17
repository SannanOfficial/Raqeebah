import Link from "next/link";

import DocsPage from "@/components/docs/DocsPage";
import {
  Aside,
  Badge,
  CodeBlock,
  Mono,
  P,
  Ref,
  Refs,
  Section,
} from "@/components/Prose";
import { docMetadata } from "@/lib/docs";

export const metadata = docMetadata("api");

export default function Page() {
  return (
    <DocsPage slug="api">
      <Section id="signing" title="Sign a request">
        <P>
          Ingest is authenticated per service with an API key, an HMAC signature
          and an expiry window. There are four steps, and the third is where
          every implementation goes wrong.
        </P>

        <Refs>
          <Ref name="1. Derive the HMAC key">
            Take the SHA-256 of the API key and hex-encode it. The{" "}
            <em>ASCII bytes of that 64-character hex string</em> are the HMAC
            key — not the raw digest. It is the same value the server stores as{" "}
            <Mono>api_key_hash</Mono>.
          </Ref>
          <Ref name="2. Take the timestamp">
            Current Unix time in whole seconds, as a decimal string.
          </Ref>
          <Ref name="3. Build the message">
            The decimal timestamp bytes, concatenated directly with the exact
            request body bytes. No separator, no method, no path.
          </Ref>
          <Ref name="4. Sign">
            HMAC-SHA256 over that message with that key, hex-encoded lowercase.
          </Ref>
        </Refs>

        <Aside>
          <strong>Sign the bytes you send, not the value you serialised.</strong>{" "}
          Re-serialising the body between signing and sending produces a
          perfectly valid signature over a different document, and every request
          comes back <Mono>bad_signature</Mono>. Build the body once, keep it,
          sign it, send it. Most HTTP clients will happily re-encode a JSON
          object for you — pass raw bytes instead.
        </Aside>

        <CodeBlock label="python">
          {`import hashlib, hmac, json, time, requests

API_KEY    = "rqb_…"
SERVICE_ID = "…"
SERVER     = "https://logs.internal:3000"

hmac_key = hashlib.sha256(API_KEY.encode()).hexdigest().encode()

body = json.dumps({"events": [event]}).encode()   # keep these exact bytes
ts   = str(int(time.time()))
sig  = hmac.new(hmac_key, ts.encode() + body, hashlib.sha256).hexdigest()

requests.post(
    f"{SERVER}/events/batch",
    data=body,                                     # not json=, which re-encodes
    headers={
        "content-type": "application/json",
        "x-service-id": SERVICE_ID,
        "x-timestamp":  ts,
        "x-signature":  sig,
    },
)`}
        </CodeBlock>

        <P>
          Check your implementation against this frozen vector before you send
          anything real. It is the same one every first-party client is tested
          against — Rust, Node and Python each pin it, which is what makes them
          the same client.
        </P>
        <CodeBlock label="known-answer vector">
          {`api key   rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
hmac key  29fb05e4e08bc745435c7d63c1776c28e931e3e2e62f1dff73cce16b67ed6b86
timestamp 1760000000
body      {"events":[]}
signature f105f9939e6d550f837a2e3dfd0869b3fd1dbfc55ba9f4dbcee6867254fcf5d9`}
        </CodeBlock>

        <Refs>
          <Ref name="x-service-id" meta="uuid">
            Which service is sending. Shown in the dashboard beside the key.
          </Ref>
          <Ref name="x-timestamp" meta="unix seconds">
            The same value that went into the message. Accepted 60 seconds into
            the past and 5 seconds into the future — the asymmetry is
            deliberate, since a slow network delays a request but cannot send it
            early.
          </Ref>
          <Ref name="x-signature" meta="lowercase hex">
            The HMAC. Compared in constant time.
          </Ref>
        </Refs>
        <P>
          An API key is <Mono>rqb_</Mono> followed by 64 lowercase hex
          characters, and it is shown once, at registration. The derived HMAC
          key is not a hardening step and must not be mistaken for one: it is
          exactly as usable as the API key itself.
        </P>
      </Section>

      <Section id="whoami" title="Check the credential">
        <P>
          Do this once at startup rather than discovering a bad key halfway
          through a night of buffered events. It reads one indexed row, writes
          nothing, and is charged no rate-limit budget.
        </P>
        <CodeBlock label="http">
          {`POST /services/whoami
x-service-id: …   x-timestamp: …   x-signature: …

{}`}
        </CodeBlock>
        <P>
          The body is <Mono>{"{}"}</Mono> and it is still signed — the signature
          covers the empty object, not nothing. Body limit 1 KiB.
        </P>
      </Section>

      <Section id="ingest" title="Send events">
        <P>
          One event or a batch. Prefer the batch: it is one signature, one
          request and one transaction.
        </P>
        <CodeBlock label="http">
          {`POST /events         — one event
POST /events/batch   — { "events": [ … ] }, up to 1000`}
        </CodeBlock>
        <CodeBlock label="one event">
          {`{
  "run_id":          "0f5c…",          // a UUID you generate per execution
  "idempotency_key": "mysender.7",     // per-run counter, namespaced
  "status":          "log",            // init | log | success | failure | finished
  "message":         "gathered 18204 rows",
  "metadata":        { "rows": 18204 },
  "timestamp":       "2026-08-14T02:00:07Z"
}`}
        </CodeBlock>

        <Refs>
          <Ref name="run_id" meta="required">
            A UUID, and it must stay one. Lifecycle deduplication is keyed on{" "}
            <Mono>run_id</Mono> alone and is not scoped by service, so two
            senders choosing the same readable name at the same instant would
            silently have each other&rsquo;s lifecycle events deduplicated away.
          </Ref>
          <Ref name="idempotency_key" meta="required">
            Unique within the run. Namespace it with something of your own —{" "}
            <Mono>cli.</Mono> and <Mono>sdk.</Mono> are taken. This is what
            makes a retry after an uncertain response safe.
          </Ref>
          <Ref name="status" meta="required">
            One of the five.{" "}
            <Link href="/docs/concepts" className="rq-link underline">
              What each means
            </Link>
            . Anything else is <Mono>bad_request</Mono>.
          </Ref>
          <Ref name="message" meta="optional">
            Up to 1 MiB. Omit it for a pure lifecycle event.
          </Ref>
          <Ref name="metadata" meta="required">
            Any JSON object, indexed for structured queries. Send{" "}
            <Mono>{"{}"}</Mono> if you have nothing.
          </Ref>
          <Ref name="timestamp" meta="required">
            RFC 3339. Up to 24 hours ahead and 90 days behind; outside that the
            event is rejected.
          </Ref>
        </Refs>
        <P>
          Bodies are capped at 2 MiB for both ingest routes, and a batch at 1000
          events. Ingest is metered per service — 1000 events a second sustained
          with a 20,000-event burst by default.
        </P>
      </Section>

      <Section id="errors" title="Read the answer">
        <P>Every error has the same shape.</P>
        <CodeBlock label="json">
          {`{ "error": "rate_limited", "message": "…" }`}
        </CodeBlock>
        <P>
          Treat <Mono>error</Mono> as an opaque string, not an enum. An
          unfamiliar code from a newer server should be classified as retryable
          and reported verbatim rather than failing to parse. These are the
          three behaviours a sender needs, and getting them wrong produces the
          three classic failures: retrying a bad signature forever, dropping
          events because the database was briefly down, and letting one
          malformed event wedge the queue.
        </P>
        <Refs>
          <Ref name="Retry — keep the events buffered" meta="stale_timestamp · rate_limited · 5xx · anything unrecognised">
            Back off and try again. <Mono>rate_limited</Mono> carries a{" "}
            <Mono>Retry-After</Mono> in whole seconds and is an ordinary answer
            rather than an exotic one: it means too fast, not wrong. Wait what it
            asks for — all three first-party SDKs honour it as a floor and add a
            little jitter on top, so a fleet given the same answer does not come
            back in the same instant. Take the exponential backoff only when
            there is no header to read.{" "}
            <Mono>stale_timestamp</Mono> is the clock, not the credential —
            re-sign with a fresh timestamp and keep going, because NTP may well
            fix it while the events wait.
          </Ref>
          <Ref name="Fatal — stop sending, keep the events" meta="invalid_api_key · bad_signature · service_revoked · unauthenticated · forbidden · not_found">
            No amount of waiting fixes a wrong key. Stop, report it to a human,
            and do not burn the buffer retrying.
          </Ref>
          <Ref name="Malformed — the batch, not the connection" meta="bad_request">
            The server refused this batch&rsquo;s content. Retrying it unchanged
            fails identically and blocks everything behind it, so bisect the
            batch down to the offending event and drop that one.
          </Ref>
        </Refs>
        <P>
          <Mono>feature_unavailable</Mono> (501) means the server was built or
          configured without that capability — similarity search with no model,
          substring search with no <Mono>pg_trgm</Mono>.
        </P>
      </Section>

      <Section id="reading" title="Reading events back">
        <P>
          The query surface is session-authenticated rather than HMAC-signed: it
          is what the dashboard uses, and a service key deliberately cannot read
          anything. Sign in with <Mono>POST /auth/login</Mono>, which sets the{" "}
          <Mono>raqeebah_session</Mono> cookie.
        </P>
        <Refs>
          <Ref name="GET /events">
            The main query. Filters, search and cursor pagination are covered in{" "}
            <Link href="/docs/search" className="rq-link underline">
              Finding things
            </Link>
            .
          </Ref>
          <Ref name="GET /events/{event_id}">One event.</Ref>
          <Ref name="GET /runs">
            Runs with their derived outcome and event counts.
          </Ref>
          <Ref name="GET /live" meta="server-sent events">
            The live stream. Keepalive every 15 seconds, and re-authorised every
            30 — so a revoked session stops receiving rather than streaming
            until it disconnects. 256 subscribers at once; past that it answers{" "}
            <Mono>429</Mono>.
          </Ref>
          <Ref name="GET /verify/{service_id}">
            Verify a service&rsquo;s chain.{" "}
            <Link href="/docs/integrity" className="rq-link underline">
              What it proves
            </Link>
            .
          </Ref>
          <Ref name="POST /events/similar">
            Semantic search, when enabled.
          </Ref>
          <Ref name="GET /capabilities">
            Which optional features this server actually has.
          </Ref>
        </Refs>
      </Section>

      <Section id="internal" title="The rest of the surface">
        <P>
          <Badge>internal</Badge>
        </P>
        <P>
          Everything below is the dashboard talking to its own server: projects,
          users, memberships, service registration and revocation, the audit
          log, analytics, and tombstoning. It is a session-cookie API shaped
          around one client, and it is documented here so you can read the
          server rather than because it is a contract. It may change between
          versions without notice; if you build on it, pin a version.
        </P>
        <Refs>
          <Ref name="Projects" meta="GET /projects · POST /projects · DELETE /projects/{id}">
            Creating and deleting requires an admin.
          </Ref>
          <Ref name="Services" meta="POST /services/register · POST /services/{id}/revoke · DELETE /services/{id} · GET /projects/{id}/services">
            Registration is what mints an API key, and shows it once.
          </Ref>
          <Ref name="Users" meta="GET /users · POST /users · DELETE /users/{id} · PUT /users/{id}/role · DELETE /users/{id}/sessions">
            Roles and revocation.{" "}
            <Link href="/docs/access" className="rq-link underline">
              Who may do what
            </Link>
            .
          </Ref>
          <Ref name="Memberships" meta="POST /users/{id}/memberships · DELETE /users/{id}/memberships/{project_id}">
            Which projects a viewer can see.
          </Ref>
          <Ref name="Session" meta="POST /auth/login · POST /auth/logout · GET /auth/me">
            Login bodies are capped at 4 KiB and metered three ways.
          </Ref>
          <Ref name="Audit and verification" meta="GET /audit · GET /verify/audit">
            The administrative record and its own chain.
          </Ref>
          <Ref name="Analytics" meta="GET /analytics">
            The dashboard overview.
          </Ref>
          <Ref name="Redaction" meta="POST /events/{event_id}/tombstone">
            Superadmin only. Removes content and keeps the proof.
          </Ref>
        </Refs>
        <P>
          Bodies on this surface are capped at 64 KiB, and 16 KiB for anything
          not listed.
        </P>
      </Section>
    </DocsPage>
  );
}
