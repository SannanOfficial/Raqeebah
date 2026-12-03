import Link from "next/link";

import DocsPage from "@/components/docs/DocsPage";
import {
  Aside,
  Code,
  CodeBlock,
  Mono,
  P,
  Ref,
  Refs,
  Section,
} from "@/components/Prose";
import { docMetadata } from "@/lib/docs";

export const metadata = docMetadata("server");

export default function Page() {
  return (
    <DocsPage slug="server">
      <Section id="binary" title="Get a binary">
        <P>
          Every release publishes a server archive for x86-64 and ARM64 Linux,
          built against glibc 2.39. It contains the binary, the licence, and the
          migrations you are about to apply.
        </P>
        <CodeBlock label="shell">
          {`tar -xzf raqeebah-server-0.1.0-x86_64-unknown-linux-gnu.tar.gz
cd raqeebah-server-0.1.0-x86_64-unknown-linux-gnu
ls
# raqeebah-server  LICENSE  README.md  .env.example  migrations/`}
        </CodeBlock>
        <P>
          Or build it from a checkout. The workspace builds the server by
          default, so no package flag is needed.
        </P>
        <Code>cargo build --release</Code>
        <P>
          That produces <Mono>target/release/raqeebah-server</Mono>. Verify a
          downloaded archive against the <Mono>SHA256SUMS</Mono> file published
          beside it before running it.
        </P>
      </Section>

      <Section id="database" title="Create the database and apply the schema">
        <P>
          Raqeebah stores its register in PostgreSQL. Create a database and a
          role for the server, then apply every file in{" "}
          <Mono>crates/server/migrations/</Mono> — or the{" "}
          <Mono>migrations/</Mono> directory inside the release archive — in
          filename order.
        </P>
        <CodeBlock label="shell">
          {`createdb raqeebah

for f in migrations/*.sql; do
    psql -d raqeebah -v ON_ERROR_STOP=1 -f "$f"
done`}
        </CodeBlock>

        <Aside>
          <strong>The server does not apply its own migrations, and this is
          deliberate.</strong>{" "}
          Applying them needs privileges the running server should not hold —
          creating tables, partitions and extensions. A process that serves
          public ingest should not also be able to reshape the schema it writes
          into. Apply them as a role that can, and run the server as one that
          cannot.
        </Aside>

        <P>
          When upgrading, apply the files that are new since the version you
          run, before starting the new binary. A server that finds the
          checkpoint tables without their post-quantum signature columns
          refuses to start and names the file to apply.
        </P>

        <P>
          Two capabilities are detected at startup rather than required.{" "}
          <Mono>pg_trgm</Mono> enables substring search, and{" "}
          <Mono>pgvector</Mono> enables similarity search; both must be created
          by a superuser, and the server runs without either.
        </P>
        <CodeBlock label="sql">
          {`CREATE EXTENSION IF NOT EXISTS pg_trgm;   -- optional: substring search
CREATE EXTENSION IF NOT EXISTS vector;    -- optional: similarity search`}
        </CodeBlock>
      </Section>

      <Section id="run" title="Run it">
        <P>
          One required setting. Every value below can be given as an environment
          variable or as the matching command-line flag, and the flag wins. A{" "}
          <Mono>.env</Mono> file beside the binary is read at startup.
        </P>
        <CodeBlock label="shell">
          {`export DATABASE_URL=postgres://raqeebah:secret@localhost:5432/raqeebah
./raqeebah-server`}
        </CodeBlock>

        <P>
          On the first start with no superadmin in the database, a terminal gets
          a prompt for an email address and a password. Where there is no
          terminal — a container, a systemd unit — set{" "}
          <Mono>INITIAL_SUPERADMIN_EMAIL</Mono> and{" "}
          <Mono>INITIAL_SUPERADMIN_PASSWORD</Mono> instead. Passwords are at
          least 12 characters and stored with Argon2.
        </P>

        <P>
          The server writes two files beside itself on first run, and both
          matter more than their size suggests.
        </P>
        <Refs>
          <Ref name="raqeebah_key" meta="SIGNING_KEY_PATH">
            The secret that signs chain checkpoints. Both signing keys — Ed25519
            and ML-DSA-65 — are derived from it, so it is still one file.
            Created on first start if absent. Back it up and keep it readable
            only by the server: lose it and previously signed checkpoints can
            no longer be attributed to this server.
          </Ref>
          <Ref name="raqeebah_integrity.db" meta="INTEGRITY_STORE_PATH">
            A small SQLite side-store, reconciled against PostgreSQL at startup.
            It is a second place the chain head is recorded, so a rollback of
            the main database does not silently roll back the register with it.
          </Ref>
        </Refs>
      </Section>

      <Section id="exposing" title="Putting it behind a proxy">
        <P>
          The server binds <Mono>0.0.0.0:3000</Mono>, hardcoded. It speaks plain
          HTTP and terminates no TLS of its own, so anything reachable beyond a
          trusted network belongs behind a reverse proxy that does. Choose one
          that offers the <Mono>X25519MLKEM768</Mono> key exchange — the
          collectors ask for it first, and it is what keeps recorded traffic
          from being decrypted later.
        </P>
        <P>
          When it is behind one, set <Mono>SECURE_COOKIES=true</Mono> so the
          session cookie carries the <Mono>Secure</Mono> attribute. The cookie
          is already <Mono>HttpOnly</Mono> and <Mono>SameSite=Lax</Mono>.
        </P>
        <P>
          Shutdown on <Mono>SIGTERM</Mono> is graceful: in-flight requests
          finish, background workers stop in a fixed order, and the connection
          pool closes. It is bounded by{" "}
          <Mono>SHUTDOWN_TIMEOUT_SECONDS</Mono>, default 30. Give a systemd unit
          or a container at least that long before it sends{" "}
          <Mono>SIGKILL</Mono>.
        </P>
      </Section>

      <Section id="reference" title="Every setting">
        <P>
          Each has a flag of the same name in kebab-case —{" "}
          <Mono>DATABASE_URL</Mono> is <Mono>--database-url</Mono>. The safety
          limits parse strictly: a value that will not parse is an error at
          startup, not a silent fall back to the default.
        </P>

        <Refs>
          <Ref name="DATABASE_URL" meta="required">
            The PostgreSQL connection string. The only setting with no default.
          </Ref>
          <Ref name="DATABASE_MAX_CONNECTIONS" meta="20">
            Size of the connection pool.
          </Ref>
          <Ref name="SIGNING_KEY_PATH" meta="./raqeebah_key">
            The checkpoint signing key. Created if missing.
          </Ref>
          <Ref name="INTEGRITY_STORE_PATH" meta="sqlite://./raqeebah_integrity.db">
            The SQLite side-store for chain heads.
          </Ref>
          <Ref name="SESSION_LIFETIME_DAYS" meta="30">
            How long a dashboard session stays valid.
          </Ref>
          <Ref name="SECURE_COOKIES" meta="false">
            Adds <Mono>Secure</Mono> to the session cookie. Turn it on behind
            TLS.
          </Ref>
          <Ref name="SHUTDOWN_TIMEOUT_SECONDS" meta="30">
            The bound on graceful shutdown.
          </Ref>
          <Ref name="INGEST_EVENTS_PER_SECOND" meta="1000">
            Sustained ingest rate per service. <Mono>0</Mono> disables ingest
            metering entirely.
          </Ref>
          <Ref name="INGEST_BURST_EVENTS" meta="20000">
            How much unused budget a service can accumulate. Must be at least
            1000 — the largest accepted batch — and at least{" "}
            <Mono>INGEST_EVENTS_PER_SECOND</Mono>; the server refuses to start
            otherwise. A burst below the largest legal batch would mean a full
            batch could never be admitted, and since a{" "}
            <Mono>429</Mono> is retryable rather than malformed, no client could
            recover from it.
          </Ref>
          <Ref name="LOGIN_ATTEMPTS_PER_MINUTE" meta="10">
            Per account.
          </Ref>
          <Ref name="LOGIN_GLOBAL_ATTEMPTS_PER_SECOND" meta="20">
            Across all accounts, which is what catches someone cycling through
            addresses.
          </Ref>
          <Ref name="LOGIN_MAX_CONCURRENT" meta="4">
            Password verifications at once. Must be no more than half of{" "}
            <Mono>DATABASE_MAX_CONNECTIONS</Mono>, checked at startup:
            verification holds a pool connection while it hashes, so enough
            concurrent logins could drain the pool and starve ingest — the exact
            outage the limit exists to prevent.
          </Ref>
          <Ref name="ENABLE_VECTOR" meta="false">
            Similarity search. Needs a model path as well; without one the
            feature stays off whatever this says.{" "}
            <Link href="/docs/search" className="rq-link underline">
              What it costs
            </Link>
            .
          </Ref>
          <Ref name="EMBEDDING_MODEL_PATH" meta="unset">
            A directory holding <Mono>config.json</Mono>,{" "}
            <Mono>tokenizer.json</Mono> and <Mono>model.safetensors</Mono>.
          </Ref>
          <Ref name="EMBEDDING_DIMS" meta="384">
            Must match the model.
          </Ref>
          <Ref name="INITIAL_SUPERADMIN_EMAIL" meta="unset">
            First-boot bootstrap where there is no terminal to prompt on.
          </Ref>
          <Ref name="INITIAL_SUPERADMIN_PASSWORD" meta="unset">
            The password for that account. At least 12 characters.
          </Ref>
        </Refs>
      </Section>

      <Section id="maintenance" title="The two one-shot commands">
        <P>
          Both do their work and exit without binding a port, so neither can be
          run against a database while this server is also serving it by
          accident.
        </P>
        <Refs>
          <Ref name="--reset-superadmin <email>">
            Prompts for a new password for that account and promotes it to
            superadmin. The way back in when the last superadmin password is
            lost.
          </Ref>
          <Ref name="--repair-audit-actors [--apply]">
            Recovers audit entries whose actor could not be attributed. Reports
            what it would do unless <Mono>--apply</Mono> is given.
          </Ref>
        </Refs>
        <P>
          Partitions are created ahead of time by a background task and again at
          startup, three months out, so no maintenance window is needed for
          them.
        </P>
      </Section>
    </DocsPage>
  );
}
