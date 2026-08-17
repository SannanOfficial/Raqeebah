import Link from "next/link";

import DocsPage from "@/components/docs/DocsPage";
import { Aside, Mono, P, Ref, Refs, Section } from "@/components/Prose";
import { docMetadata } from "@/lib/docs";

export const metadata = docMetadata("overview");

export default function Page() {
  return (
    <DocsPage slug="overview">
      <Section id="pieces" title="The four pieces">
        <P>
          Raqeebah is a server, a database, a dashboard, and whatever you use to
          send events. Only the first two are required to store anything; the
          dashboard is how you read it, and the collection points are how it
          gets there.
        </P>

        <Refs>
          <Ref name="The server" meta="raqeebah-server">
            One process. It accepts events, stores them in PostgreSQL as a
            hash-chained register, serves the dashboard&rsquo;s queries and
            holds the live event stream open. It binds{" "}
            <Mono>0.0.0.0:3000</Mono>.{" "}
            <Link href="/docs/server" className="rq-link underline">
              Standing it up
            </Link>
            .
          </Ref>
          <Ref name="PostgreSQL" meta="15 or newer">
            Where the register lives. You create the database and apply the
            schema yourself — the server deliberately does not apply its own
            migrations.
          </Ref>
          <Ref name="The dashboard">
            The operator UI: projects, users and roles, live event and run
            views, search, and chain verification. Registering a service here is
            what produces an API key.
          </Ref>
          <Ref name="A collection point">
            The CLI, an SDK, or your own HTTP client. All of them send the same
            thing the same way.
          </Ref>
        </Refs>

        <Aside>
          <strong>The CLI and the SDK are client-side.</strong>{" "}
          <Mono>raqeebah run</Mono> and <Mono>raqeebah watch</Mono> sit on the
          machine your code runs on, not on the Raqeebah server. Nothing is
          installed centrally to start watching a new process — you register a
          service in the dashboard and point a collection point at it.
        </Aside>
      </Section>

      <Section id="order" title="The order to bring them up in">
        <P>
          Each step depends on the one before it, and the third is the one
          people skip.
        </P>

        <Refs>
          <Ref name="1" meta="database">
            Create a PostgreSQL database and apply every file in{" "}
            <Mono>crates/server/migrations/</Mono> in filename order, as a user
            that may create tables and extensions.
          </Ref>
          <Ref name="2" meta="server">
            Give the binary a <Mono>DATABASE_URL</Mono> and run it. On a
            terminal it will prompt you to create the first superadmin.{" "}
            <Link href="/docs/server" className="rq-link underline">
              Running the server
            </Link>
            .
          </Ref>
          <Ref name="3" meta="dashboard">
            Sign in, create a project, and register a service for each process
            you want watched. The API key is shown once, at registration.
          </Ref>
          <Ref name="4" meta="send">
            On the machine that process lives on, install the{" "}
            <Link href="/docs/cli" className="rq-link underline">
              CLI
            </Link>{" "}
            or add an SDK —{" "}
            <Link href="/docs/sdk" className="rq-link underline">
              Rust
            </Link>
            ,{" "}
            <Link href="/docs/node" className="rq-link underline">
              Node
            </Link>{" "}
            or{" "}
            <Link href="/docs/python" className="rq-link underline">
              Python
            </Link>
            . Events start appearing in the dashboard as they arrive.
          </Ref>
        </Refs>
      </Section>

      <Section id="choosing" title="Which collection point">
        <P>
          They differ only in how they learn that something happened. What
          follows is identical: build an event, write it to a local buffer, sign
          the exact bytes, post them, and clear the buffer only once the server
          has confirmed them.
        </P>

        <Refs>
          <Ref name="raqeebah run" meta="you cannot change the program">
            A transparent prefix in front of any command. It prints the
            command&rsquo;s output as it arrives and exits with the
            command&rsquo;s own exit code, so it drops into a cron entry or a
            systemd <Mono>ExecStart</Mono> without changing behaviour. It only
            ever learns an exit code, so it reports <Mono>finished</Mono> rather
            than guessing at success.
          </Ref>
          <Ref name="raqeebah watch" meta="something already writes a log file">
            Follows a text file through rotation and truncation, and remembers
            where it had reached.
          </Ref>
          <Ref name="An SDK" meta="you own the code">
            Called from inside the work, so it knows what it was measuring and
            asserts <Mono>success</Mono> or <Mono>failure</Mono> outright. Also
            gives you logging hooks that capture an existing setup —{" "}
            <Mono>tracing</Mono> or <Mono>log</Mono> in{" "}
            <Link href="/docs/sdk" className="rq-link underline">
              Rust
            </Link>
            , <Mono>pino</Mono> or <Mono>winston</Mono> in{" "}
            <Link href="/docs/node" className="rq-link underline">
              Node
            </Link>
            , <Mono>logging</Mono> in{" "}
            <Link href="/docs/python" className="rq-link underline">
              Python
            </Link>
            . All three have the same surface and send the same bytes.
          </Ref>
          <Ref name="The HTTP API" meta="anything else">
            For a language with no SDK yet,{" "}
            <Link href="/docs/api" className="rq-link underline">
              the API reference
            </Link>{" "}
            is everything you need to write one.
          </Ref>
        </Refs>
      </Section>

      <Section id="rest" title="Everything else">
        <Refs>
          <Ref name="Runs and events">
            The data model: what a run is, what the five statuses mean, and why
            an outcome is derived rather than stored.{" "}
            <Link href="/docs/concepts" className="rq-link underline">
              Read it
            </Link>
            .
          </Ref>
          <Ref name="Finding things">
            Full-text, substring and metadata search, cursor pagination, and
            optional similarity search.{" "}
            <Link href="/docs/search" className="rq-link underline">
              Read it
            </Link>
            .
          </Ref>
          <Ref name="Proving nothing changed">
            Hash chains, signed checkpoints, verification, and redaction that
            removes content without breaking the proof.{" "}
            <Link href="/docs/integrity" className="rq-link underline">
              Read it
            </Link>
            .
          </Ref>
          <Ref name="Users and keys">
            Roles, capabilities, project membership, and the two credential
            types that never meet.{" "}
            <Link href="/docs/access" className="rq-link underline">
              Read it
            </Link>
            .
          </Ref>
        </Refs>
      </Section>
    </DocsPage>
  );
}
