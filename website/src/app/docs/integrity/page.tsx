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

export const metadata = docMetadata("integrity");

export default function Page() {
  return (
    <DocsPage slug="integrity">
      <Section id="verify" title="Ask whether it changed">
        <P>One request per service.</P>
        <CodeBlock label="http">{`GET /verify/{service_id}`}</CodeBlock>
        <P>
          The server walks that service&rsquo;s chain, recomputes every link,
          and checks the signed checkpoints against the public keys. The answer
          is about the record, not about how much you trust the person serving
          it: a break names the sequence number where the chain stops
          reconciling, so you know not only that something changed but where.
        </P>
        <P>
          Any signed-in user may run it. There is a second chain over
          administrative actions, verified separately at{" "}
          <Mono>GET /verify/audit</Mono>, which needs the right to manage users
          — the people who can act are the people who should be checking the
          record of it.
        </P>
      </Section>

      <Section id="chain" title="What is actually chained">
        <P>
          Each service has its own chain, so a busy service cannot slow down
          another&rsquo;s writes and a compromised one cannot invalidate
          everybody.
        </P>
        <Refs>
          <Ref name="content_salt">
            Random bytes stored with the event. Without it, a short message from
            a known set — a status word, an id — could be confirmed by guessing
            and hashing.
          </Ref>
          <Ref name="content_hash">
            A hash over the event&rsquo;s content and its salt. This is what
            survives redaction.
          </Ref>
          <Ref name="chain_hash">
            Derived from the previous event&rsquo;s chain hash and this
            event&rsquo;s content hash. Changing any event changes every chain
            hash after it, which is what makes a quiet edit visible.
          </Ref>
          <Ref name="sequence_number">
            Position in the chain. Gaps are as meaningful as mismatches.
          </Ref>
        </Refs>
        <P>
          Events are never updated in place, and the database is hardened
          against it where PostgreSQL allows. A correction is a new event, not
          an edit.
        </P>
      </Section>

      <Section id="checkpoints" title="Signed checkpoints">
        <P>
          A chain proves internal consistency: it shows nobody edited one row
          and left the rest alone. It does not, by itself, stop someone
          rewriting the whole chain from a chosen point and recomputing every
          hash after it.
        </P>
        <P>
          So the chain head is signed periodically, with keys the server derives
          from the secret at <Mono>SIGNING_KEY_PATH</Mono>. A rewrite would have
          to forge those signatures too. The head is also recorded in a small
          SQLite side-store, reconciled at startup, so that a restore of the
          PostgreSQL database to an earlier point does not silently roll the
          register back with it.
        </P>
        <Aside>
          Back up the signing key, and keep it readable only by the server. Lose
          it and existing checkpoints can no longer be attributed; leak it and
          they stop meaning anything.
        </Aside>
      </Section>

      <Section id="post-quantum" title="Signed twice, on purpose">
        <P>
          Every checkpoint carries two signatures over the same chain head: one
          Ed25519, one ML-DSA-65 — the lattice signature standardised as FIPS
          204. A large enough quantum computer breaks Ed25519. ML-DSA is built
          to withstand one. A checkpoint counts only when both verify, so
          forging it means breaking both, and a flaw found in either scheme
          alone leaves the checkpoints standing.
        </P>
        <P>
          A register is kept for years, and a checkpoint is the evidence that
          it was not rewritten in the meantime. Whoever could one day forge the
          signature could rewrite a chain and sign it again, so the signature
          has to be one that will still hold then. The chain itself needs no
          such help: it is SHA-256, which a quantum computer weakens and does
          not break.
        </P>
        <P>
          Checkpoints written by a server that signed only with Ed25519 are
          countersigned once, the first time it starts on the current schema —
          while a valid Ed25519 signature is still proof of something. It
          happens once and is recorded in the side-store. After that a
          checkpoint with no ML-DSA signature is reported by{" "}
          <Mono>/verify</Mono> as <Mono>missing_post_quantum_signature</Mono>,
          like any other break.
        </P>
        <P>
          The same reasoning applies to events in transit, where the risk is
          traffic recorded now and decrypted later. Each connection offers the
          hybrid <Mono>X25519MLKEM768</Mono> key exchange first and falls back
          to X25519 where the other end has no ML-KEM.
        </P>
        <Refs>
          <Ref name="CLI and Rust SDK">
            Built in. Nothing to configure.
          </Ref>
          <Ref name="Node SDK">
            Uses Node&rsquo;s own TLS, so it depends on the OpenSSL Node was
            built with: 3.5 or later.{" "}
            <Mono>node -p process.versions.openssl</Mono> prints it.
          </Ref>
          <Ref name="Python SDK">
            Uses the interpreter&rsquo;s <Mono>ssl</Mono> module, with the same
            requirement.{" "}
            <Mono>python -c &quot;import ssl; print(ssl.OPENSSL_VERSION)&quot;</Mono>{" "}
            prints it.
          </Ref>
          <Ref name="Server to PostgreSQL">
            Offered by the server on every connection. PostgreSQL chooses from
            its own <Mono>ssl_groups</Mono> setting, and the default list has no
            ML-KEM: add <Mono>X25519MLKEM768</Mono> to it.
          </Ref>
        </Refs>
        <P>
          The server terminates no TLS itself, so the last link is whatever
          sits{" "}
          <Link href="/docs/server#exposing" className="rq-link underline">
            in front of it
          </Link>
          . That proxy has to offer the exchange too, or the collectors fall
          back.
        </P>
      </Section>

      <Section id="redaction" title="Removing content without breaking the proof">
        <P>
          Sometimes a line has to go — a password pasted into a log, a name that
          should never have been there, a deletion request. Deleting the row
          would break the chain from that point on, and a register that breaks
          whenever it is used correctly is not one anybody will keep.
        </P>
        <CodeBlock label="http">
          {`POST /events/{event_id}/tombstone`}
        </CodeBlock>
        <P>What that does, in one transaction:</P>
        <Refs>
          <Ref name="Clears the message">
            And the search index entry with it, so it cannot be found by the
            words it used to contain.
          </Ref>
          <Ref name="Destroys the salt">
            This is the part that matters. The hash stays, but without the salt
            the content cannot be recovered by guessing and hashing candidates —
            which is exactly what an unsalted hash of a short message would
            allow.
          </Ref>
          <Ref name="Keeps the content hash">
            So every chain link either side of it still reconciles, and{" "}
            <Mono>/verify</Mono> still passes.
          </Ref>
          <Ref name="Records a tombstone and an audit entry">
            The removal is itself part of the record. You can see that something
            was removed, when, and by whom — you simply cannot see what it was.
          </Ref>
        </Refs>
        <P>
          Superadmin only.{" "}
          <Link href="/docs/access" className="rq-link underline">
            Roles and capabilities
          </Link>
          . An embedded event loses its embedding and cannot acquire another.
        </P>
      </Section>

      <Section id="audit" title="The audit log">
        <P>
          Administrative actions — creating and deleting projects, registering
          and revoking services, changing roles, redacting events — are recorded
          against the user who took them, on a chain of their own with its own
          signatures.
        </P>
        <CodeBlock label="http">{`GET /audit`}</CodeBlock>
        <P>
          The audit entry deliberately carries no foreign key to the users
          table. A record of who did something must not disappear because that
          account was later deleted, and a foreign key would make deleting a
          user either impossible or quietly destructive. If entries are ever
          left without a resolvable actor, the server has a repair pass:{" "}
          <Mono>--repair-audit-actors</Mono>, which reports what it would do
          unless you add <Mono>--apply</Mono>.
        </P>
      </Section>

      <Section id="limits" title="What this does and does not prove">
        <P>
          It proves that what reached the server has not been altered since,
          and that nothing has been removed from the middle of the record
          without leaving a mark.
        </P>
        <P>
          It does not prove that what reached the server was true. A service
          sending wrong data faithfully records wrong data, and a service key
          that has been stolen can write events that verify perfectly. That is
          what per-service keys and revocation are for: each key can do nothing
          but send events for its own service, and{" "}
          <Link href="/docs/access" className="rq-link underline">
            revoking one
          </Link>{" "}
          is immediate.
        </P>
      </Section>
    </DocsPage>
  );
}
