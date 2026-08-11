import type { ReactNode } from "react";

import Console from "@/components/Console";
import ContactForm from "@/components/ContactForm";
import KineticHeadline from "@/components/KineticHeadline";
import Plate from "@/components/Plate";
import ThemeToggle from "@/components/ThemeToggle";
import { issuesUrl, site } from "@/lib/site";

export default function Home() {
    return (
        <div className="min-h-screen">
            {/* One straight column. The asymmetric offsets and the bleed are gone —
          the poster is carried by type, rules and the flood, not by the grid. */}
            <div className="mx-auto w-full max-w-[72rem] px-4 sm:px-6 lg:px-10">
                <header className="flex items-center justify-between gap-6 py-5">
                    <a href="#top" className="rq-mono uppercase tracking-[0.18em]">
                        Raqeebah
                    </a>
                    <nav className="rq-mono flex items-center gap-4 sm:gap-5">
                        <a href={site.repo} className="rq-link" target="_blank" rel="noreferrer">
                            github <span aria-hidden>↗</span>
                        </a>
                        <ThemeToggle />
                    </nav>
                </header>

                {/* --- Hero ------------------------------------------------------ */}
                <div id="top" className="rq-rule pt-10 sm:pt-14">
                    <h1 className="rq-mega">
                        <KineticHeadline text="EVERY LINE" />
                    </h1>
                    <p className="rq-sub mt-6 max-w-[40ch]">
                        your services write, kept complete and tamper-evident.
                        Self-hosted log monitoring in Rust.
                    </p>
                </div>

                {/* --- The one interactive thing on the page --------------------- */}
                <div className="mt-16 md:mt-24">
                    <Plate
                        id="console"
                        tab="live"
                        title="SEE IT IN ACTION"
                        intro={
                            <>
                                Lines arrive from every service you run. Search them. Change one
                                and the chain stops verifying. Delete them, and the content is removed, while the hash remains.
                            </>
                        }
                    >
                        <Console />
                    </Plate>
                </div>

                {/* --- What it's for -------------------------------------------- */}
                <section aria-labelledby="uses-title" className="mt-24">
                    <SectionTab>what it&rsquo;s for</SectionTab>
                    <h2 id="uses-title" className="rq-plate-title mt-3">
                        Where it earns its keep
                    </h2>
                    <dl className="mt-8 border-t-[3px] border-ink md:grid md:grid-cols-2 md:gap-x-14">
                        <Term term="cron" heading="Scheduled jobs">
                            Know whether last night&rsquo;s job actually ran, what it did, and
                            where it stopped. Every run opens and closes with a recorded
                            lifecycle event, so a job that never started looks different from
                            one that failed halfway.
                        </Term>
                        <Term term="fleet" heading="Many services, one register">
                            Web servers, workers and cron boxes all reporting into a single
                            dashboard, each with its own API key you can revoke on its own,
                            and per-project roles over who sees what.
                        </Term>
                        <Term term="triage" heading="Incident forensics">
                            Find the run that broke by searching the message, then narrow it
                            with the metadata your own services attach — host, region,
                            customer, whatever you tag.
                        </Term>
                        <Term term="audit" heading="Audit and compliance">
                            Show a record was not altered after the fact: hash chains,
                            periodically signed checkpoints, administrative actions attributed
                            to a user, and redaction that removes content without breaking the
                            proof.
                        </Term>
                    </dl>
                </section>

                <div className="mt-24 grid gap-16 md:grid-cols-2">
                    {/* --- Four ways in ------------------------------------------- */}
                    <section aria-labelledby="ways-title">
                        <SectionTab>four ways in</SectionTab>
                        <h2 id="ways-title" className="rq-plate-title mt-3">
                            Whatever writes it, we take it
                        </h2>
                        <p className="rq-body mt-4 max-w-[52ch]">
                            All four run alongside your code, not on the Raqeebah server, and
                            all four send the same thing the same way: an HTTP POST carrying
                            text, authenticated with the service&rsquo;s own API key,
                            HMAC-signed and bounded by an expiry window.
                        </p>

                        <dl className="mt-8 border-t-[3px] border-ink">
                            <Term term="run" heading="Wrap a process">
                                Raqeebah starts it, stays with it, and broadcasts everything it
                                writes.
                                <Code>raqeebah run [project] [process] python app.py</Code>
                            </Term>
                            <Term term="sdk" heading="Track a function">
                                From the Rust, Python or Node.js SDK. Each tracker records its
                                initiation, its execution, and whether it succeeded.
                            </Term>
                            <Term term="watch" heading="Follow a file">
                                Report changes to a text file as they happen, without touching
                                the program that writes it.
                                <Code>raqeebah watch [project] [process] file.txt</Code>
                            </Term>
                            <Term term="hook" heading="Keep your logger">
                                Attach once at startup to Python&rsquo;s <Mono>logging</Mono> or
                                Node&rsquo;s <Mono>winston</Mono> and <Mono>pino</Mono>. Every
                                call through it is captured and tagged.
                            </Term>
                        </dl>

                    </section>

                    {/* --- Integrity ---------------------------------------------- */}
                    <section aria-labelledby="integrity-title">
                        <SectionTab>integrity</SectionTab>
                        <h2 id="integrity-title" className="rq-plate-title mt-3">
                            What arrives is what stays
                        </h2>
                        <dl className="mt-8 border-t-[3px] border-ink">
                            <Term term="chain" heading="Hash-chained entries">
                                Each event carries a salted content hash, and each chain hash
                                is derived from the one before it.
                            </Term>
                            <Term term="sign" heading="Signed checkpoints">
                                The chain head is signed periodically against a named key, so
                                a run can be verified rather than taken on trust.
                            </Term>
                            <Term term="audit" heading="Every action attributed">
                                Events are never updated in place. Administrative actions are
                                recorded against the user who took them, with viewer, admin
                                and superadmin roles scoped per project.
                            </Term>
                            <Term term="keys" heading="Keys you can revoke">
                                Each service holds its own API key, stored hashed and
                                revocable on its own.
                            </Term>
                        </dl>
                        <p className="rq-note mt-8 max-w-[52ch]">
                            Underneath, events are partitioned by month, indexed for
                            full-text search and for structured queries over the metadata
                            your services attach, and rolled up hourly per service.
                        </p>
                    </section>
                </div>

                {/* --- Scope ------------------------------------------------------ */}
                <section aria-labelledby="scope-title" className="mt-24">
                    <SectionTab>scope</SectionTab>
                    <h2 id="scope-title" className="rq-plate-title mt-3">
                        What Raqeebah leaves alone
                    </h2>
                    <ul className="mt-8 list-none border-t-[3px] border-ink p-0 md:grid md:grid-cols-3 md:gap-x-12">
                        <li className="rq-body border-b border-rule py-4">
                            Remote file changes are not tracked.
                        </li>
                        <li className="rq-body border-b border-rule py-4">
                            Changes made over the network are not tracked.
                        </li>
                        <li className="rq-body border-b border-rule py-4">
                            Asynchronous and buffered logging can arrive late. It is never
                            lost.
                        </li>
                    </ul>
                </section>

                {/* --- Getting started ------------------------------------------- */}
                <section aria-labelledby="start-title" className="mt-24">
                    <SectionTab>start</SectionTab>
                    <h2 id="start-title" className="rq-plate-title mt-3">
                        Four steps to a live register
                    </h2>
                    <ol className="mt-8 list-none border-t-[3px] border-ink p-0 md:grid md:grid-cols-2 md:gap-x-14">
                        <Step n="1">
                            Get the server: download a release binary, or build it from source
                            with <Mono>cargo build --release</Mono>.
                        </Step>
                        <Step n="2">
                            Point it at a PostgreSQL database with the schema from{" "}
                            <Mono>crates/server/migrations/</Mono> applied, by setting{" "}
                            <Mono>DATABASE_URL</Mono> or passing{" "}
                            <Mono>--database-url</Mono>.
                        </Step>
                        <Step n="3">
                            Run it. It listens on port <Mono>3000</Mono>. Open the dashboard
                            there to create your projects and users, and to generate an API
                            key for each service.
                        </Step>
                        <Step n="4">
                            At every point you want watched, install the CLI or add the SDK.
                            The dashboard updates live over websockets.
                        </Step>
                    </ol>
                </section>

                {/* --- Contact ---------------------------------------------------- */}
                <section aria-labelledby="contact-title" className="rq-rule mt-24 pt-12">
                    <SectionTab>contact</SectionTab>
                    <h2 id="contact-title" className="rq-plate-title mt-3">
                        Suggestions, questions, bugs
                    </h2>
                    <p className="rq-body mt-4 max-w-[58ch]">
                        Bugs and feature requests belong in{" "}
                        <a href={issuesUrl} className="rq-link underline" target="_blank" rel="noreferrer">
                            the repository&rsquo;s issues
                        </a>
                        , where they stay visible to everyone. For anything else (Including security issues), this form
                        reaches {site.author} directly.
                    </p>
                    <div className="mt-10">
                        <ContactForm />
                    </div>
                    <p className="rq-note mt-8">
                        Or write to{" "}
                        <a href={`mailto:${site.email}`} className="rq-link underline">
                            {site.email}
                        </a>
                        .
                    </p>
                </section>

                <footer className="rq-rule mt-20 flex flex-col gap-3 py-8 sm:flex-row sm:items-center sm:justify-between">
                    <p className="rq-mono" style={{ color: "var(--rq-muted)" }}>
                        {site.license} licensed · © 2026 {site.author}
                    </p>
                    <a href={site.repo} className="rq-mono rq-link" target="_blank" rel="noreferrer">
                        source <span aria-hidden>↗</span>
                    </a>
                </footer>
            </div>
        </div>
    );
}

/* --- Small building blocks ------------------------------------------------ */

function SectionTab({ children }: { children: ReactNode }) {
    return <span className="rq-tab rq-plate-tab">{children}</span>;
}

function Mono({ children }: { children: ReactNode }) {
    return <code className="rq-mono">{children}</code>;
}

function Code({ children }: { children: ReactNode }) {
    return (
        <pre
            tabIndex={0}
            role="group"
            aria-label="Example command"
            className="rq-mono mt-3 overflow-x-auto border-2 border-ink px-3 py-2"
        >
            <code>
                <span className="mr-2 select-none" style={{ color: "var(--rq-muted)" }}>
                    $
                </span>
                {children}
            </code>
        </pre>
    );
}

function Term({
    term,
    heading,
    children,
}: {
    term: string;
    heading: string;
    children: ReactNode;
}) {
    return (
        <div className="grid gap-x-5 gap-y-1 border-b border-rule py-4 sm:grid-cols-[4.5rem_minmax(0,1fr)]">
            <dt className="rq-mono">{term}</dt>
            <dd className="m-0 min-w-0">
                <p className="font-medium">{heading}</p>
                <div className="rq-note mt-1">{children}</div>
            </dd>
        </div>
    );
}

function Step({ n, children }: { n: string; children: ReactNode }) {
    return (
        <li className="grid gap-x-5 border-b border-rule py-4 sm:grid-cols-[4.5rem_minmax(0,1fr)]">
            <span className="rq-mono rq-plate-tab h-fit w-fit px-2 py-0.5">{n}</span>
            <span className="rq-body">{children}</span>
        </li>
    );
}
