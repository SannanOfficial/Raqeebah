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

export const metadata = docMetadata("cli");

export default function Page() {
  return (
    <DocsPage slug="cli">
      <Section id="install" title="Install it">
        <P>
          On the machine that runs the process you want watched — not on the
          Raqeebah server. The script verifies a SHA-256 checksum before
          installing anything, never calls <Mono>sudo</Mono>, and installs to{" "}
          <Mono>~/.local/bin</Mono>.
        </P>
        <Code>curl -fsSL https://raqeebah.syedsannan.com/install.sh | sh</Code>
        <P>
          If piping a script into a shell is not to your taste, every release
          publishes binaries and a <Mono>SHA256SUMS</Mono> file to check them
          against. Download, verify, and move the binary onto your{" "}
          <Mono>PATH</Mono> by hand. Windows is binaries-only; the script covers
          Linux and macOS.
        </P>
      </Section>

      <Section id="point" title="Point it at your server">
        <P>Two commands, once per machine.</P>
        <CodeBlock label="shell">
          {`raqeebah init server https://your-raqeebah-server:3000
raqeebah init service [project] [process] --service-id [id from the dashboard]`}
        </CodeBlock>
        <P>
          <Mono>init server</Mono> checks the address is really a Raqeebah
          server before writing it down. <Mono>init service</Mono> then asks the
          server who that service id belongs to, and refuses if the project and
          process names you typed do not match the ones it was registered
          under — so a key pasted into the wrong machine fails here rather than
          filing a month of events under the wrong process.
        </P>

        <Aside>
          <strong>There is deliberately no <Mono>--api-key</Mono> flag.</strong>{" "}
          The key is read from a prompt, so it stays out of your shell history
          and out of the process table. Use <Mono>--api-key-stdin</Mono> to pipe
          it in from a secrets manager. The config file it is written to is
          created <Mono>0600</Mono>, and it holds only service keys — the CLI
          never sees a dashboard password, and a service key can do nothing but
          send events for its own service.
        </Aside>
      </Section>

      <Section id="run" title="Wrap a process">
        <P>
          Put <Mono>raqeebah run</Mono> in front of any command. Everything it
          writes to stdout and stderr is broadcast, and also printed to your
          terminal as it arrives.
        </P>
        <CodeBlock label="shell">
          {`raqeebah run billing nightly python report.py
raqeebah run billing nightly node index.js
raqeebah run billing nightly ./process.sh`}
        </CodeBlock>
        <P>
          It is a transparent prefix, not a daemon. It stays in the foreground
          and exits with the command&rsquo;s own exit code, so it drops into a
          cron entry or a systemd <Mono>ExecStart</Mono> without changing how
          that thing behaves — and backgrounding stays yours to decide, as with{" "}
          <Mono>time</Mono> or <Mono>nohup</Mono>.
        </P>
        <CodeBlock label="crontab">
          {`0 2 * * *  /home/app/.local/bin/raqeebah run billing nightly /usr/bin/python3 /srv/report.py`}
        </CodeBlock>
        <P>
          The <Mono>--</Mono> separator is only needed when the wrapped command
          itself begins with a hyphen.
        </P>
        <Code>raqeebah run billing nightly -- --weird-program</Code>
      </Section>

      <Section id="watch" title="Follow a file">
        <P>
          For a program you cannot wrap but that already writes a log file.
        </P>
        <Code>raqeebah watch web access /var/log/app/access.log</Code>
        <P>
          It follows the file through rotation and truncation, and remembers
          where it had reached — so lines written while it was stopped are
          picked up when it starts again. It starts at the end of the file
          rather than replaying its history, unless you pass{" "}
          <Mono>--from-start</Mono>.
        </P>
        <P>
          Also foreground, and long-lived by nature. Run it under systemd or a
          supervisor if it should survive a logout.
        </P>
        <CodeBlock label="systemd unit">
          {`[Service]
ExecStart=/home/app/.local/bin/raqeebah watch web access /var/log/app/access.log
Restart=always
# The CLI flushes what it has buffered on the way out.
TimeoutStopSec=20`}
        </CodeBlock>
      </Section>

      <Section id="buffering" title="What happens when the server is down">
        <P>
          Nothing you notice. Every line is written to a local SQLite buffer
          before it is sent, and cleared only once the server confirms it, so an
          outage delays delivery rather than losing it. The wrapped process is
          never blocked on the network, and problems are reported on stderr
          rather than raised into the work.
        </P>
        <P>
          On exit, the CLI waits up to <Mono>--flush-timeout</Mono> seconds
          (default 10) for the buffer to drain. Whatever has not gone by then
          stays on disk and goes out at the next start.
        </P>
      </Section>

      <Section id="reference" title="Every command">
        <Refs>
          <Ref name="init server <url>" meta="--force">
            Records the server address for this machine.{" "}
            <Mono>--force</Mono> overwrites an existing one.
          </Ref>
          <Ref
            name="init service <project> <process>"
            meta="--service-id --api-key-stdin --as-typed --force"
          >
            Stores one service credential. <Mono>--api-key-stdin</Mono> reads
            the key from standard input instead of prompting;{" "}
            <Mono>--as-typed</Mono> keeps your names rather than adopting the
            server&rsquo;s.
          </Ref>
          <Ref
            name="run <project> <process> [--] <command>…"
            meta="--flush-timeout --max-line-bytes"
          >
            Wraps a command. Exits with the command&rsquo;s exit code.
          </Ref>
          <Ref
            name="watch <project> <process> <file>"
            meta="--from-start --interval --flush-timeout --max-line-bytes"
          >
            Follows a file. <Mono>--interval</Mono> is the poll interval in
            milliseconds, default 250.
          </Ref>
        </Refs>

        <P>
          <Mono>--max-line-bytes</Mono> caps a single line before it is
          buffered; longer lines are truncated rather than dropped.
        </P>
      </Section>

      <Section id="files" title="Where it keeps things">
        <Refs>
          <Ref name="Config" meta="RAQEEBAH_CONFIG">
            <Mono>~/.config/raqeebah/config.toml</Mono> on Linux, the equivalent
            application-support directory on macOS and Windows. Mode{" "}
            <Mono>0600</Mono>. Holds the server URL and one credential per{" "}
            <Mono>(project, process)</Mono> pair; a duplicate pair is a parse
            error rather than a last-one-wins surprise.
          </Ref>
          <Ref name="Buffer" meta="RAQEEBAH_DATA_DIR">
            A SQLite database per service, under the platform&rsquo;s local data
            directory. Safe to delete when nothing is running, at the cost of
            whatever had not been delivered.
          </Ref>
        </Refs>
        <P>
          Sending from inside your own program instead? The{" "}
          <Link href="/docs/sdk" className="rq-link underline">
            Rust
          </Link>
          ,{" "}
          <Link href="/docs/node" className="rq-link underline">
            Node
          </Link>{" "}
          and{" "}
          <Link href="/docs/python" className="rq-link underline">
            Python
          </Link>{" "}
          SDKs write the same buffer and can assert an outcome rather than
          reporting an exit code.
        </P>
      </Section>
    </DocsPage>
  );
}
