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
import { issuesUrl, site } from "@/lib/site";

export const metadata = docMetadata("contributing");

export default function Page() {
  return (
    <DocsPage slug="contributing">
      <Section id="shape" title="One pull request, one thing">
        <P>
          One or two commits, one context. The subject describes the change and
          the body describes why it was needed.
        </P>
        <P>
          A pull request carrying a broad list of features is not accepted,
          however good each item is. This is not about size — a single change
          can be large. It is that a mixed PR cannot be reviewed as a unit and
          cannot be reverted as one either: when one of the five features turns
          out to be wrong, undoing it means picking it back out of a commit that
          also holds four things worth keeping. Sent separately, each one can be
          judged, merged and, if it comes to it, backed out on its own.
        </P>
        <P>
          If a change needs a refactor first, that is two pull requests: the
          refactor, which changes no behaviour, and then the change, which is
          small because the refactor already landed.
        </P>
      </Section>

      <Section id="llm" title="Using an LLM">
        <P>
          Allowed. There is no disclosure ritual and no penalty attached to the
          tool.
        </P>
        <Aside>
          The condition is ownership. Whoever opens the pull request has read
          every line, understands why each one is there, and can answer for it
          in review — including the parts that look obvious.
        </Aside>
        <P>
          If a reviewer asks why a lock is held across that await, or why that
          error is swallowed, &ldquo;the model wrote it that way&rdquo; is not
          an answer, and the PR waits until it is. What that rules out in
          practice is generated code that was never read: plausible functions
          that duplicate something already in <Mono>crates/core</Mono>, comments
          describing behaviour the code does not have, tests that assert what
          the implementation happens to do rather than what it should, and error
          handling invented to make a compiler quiet.
        </P>
      </Section>

      <Section id="checks" title="Run what CI runs">
        <CodeBlock label="shell">
          {`cargo fmt --all --check

DATABASE_URL=postgres://postgres:postgres@localhost:5432/raqeebah_test \\
  cargo test --workspace

cargo clippy -p raqeebah --all-targets -- -D warnings
cargo clippy -p raqeebah-core --all-targets -- -D warnings
cargo clippy -p raqeebah-sdk --all-targets --all-features -- -D warnings
cargo clippy -p server --all-targets

cargo check -p raqeebah-sdk --all-targets   # default features: the hooks are gated

shellcheck website/public/install.sh`}
        </CodeBlock>
        <P>
          The integration tests skip without a database, so run them with one.
          Only the Rust is in CI, so anything else you touched is your check to
          run: <Mono>npm run lint &amp;&amp; npm run build</Mono> in{" "}
          <Mono>website/</Mono>, <Mono>npm run check</Mono> in{" "}
          <Mono>dashboard/</Mono> and <Mono>sdks/node/</Mono>, and{" "}
          <Mono>ruff check . &amp;&amp; ruff format --check . &amp;&amp; pytest</Mono>{" "}
          in <Mono>sdks/python/</Mono>.
        </P>
      </Section>

      <Section id="careful" title="Three things that break quietly">
        <Refs>
          <Ref name="Applied migrations are never edited">
            Checksums drift silently. Add a new migration file instead.
          </Ref>
          <Ref name="install.sh is a contract with the release workflow">
            The CLI archive name, the directory inside it and the binary inside
            that are all reconstructed by the script. Change any of them and
            installs break after someone has already piped the script into a
            shell.
          </Ref>
          <Ref name="hmac and sha2 are pinned three ways">
            Across the core, the CLI and the server. The server verifies
            signatures the core produces, so a version that drifts on one side
            only fails at runtime.
          </Ref>
        </Refs>
        <P>
          Both front ends have a design skill that must be loaded before their
          UI is changed. They hold the palette, the theming and contrast rules,
          the motion budget and the invariants that are easiest to break by
          tidying.
        </P>
      </Section>

      <Section id="canonical" title="The canonical copy">
        <P>
          <Mono>CONTRIBUTING.md</Mono> in the repository is the version that
          governs, and it has more detail than this page — the full check list,
          the commit convention and what lives where. GitHub shows it when you
          open a pull request.
        </P>
        <P>
          Bugs and feature requests belong in{" "}
          <a
            href={issuesUrl}
            className="rq-link underline"
            target="_blank"
            rel="noreferrer"
          >
            the issues
          </a>
          , where they stay visible. Anything that should not be discussed in
          public — a security problem above all — goes to the contact form on
          the home page, or to {site.email}, and not to an issue.
        </P>
      </Section>
    </DocsPage>
  );
}
