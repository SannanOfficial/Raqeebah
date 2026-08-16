import Link from "next/link";
import type { ReactNode } from "react";

import Column from "@/components/Column";
import Console from "@/components/Console";
import ContactForm from "@/components/ContactForm";
import KineticHeadline from "@/components/KineticHeadline";
import PatreonBadge from "@/components/PatreonBadge";
import Plate from "@/components/Plate";
import { Code, Mono, SectionTab, Step, Term } from "@/components/Prose";
import SiteFooter from "@/components/SiteFooter";
import SiteHeader from "@/components/SiteHeader";
import { issuesUrl, site } from "@/lib/site";

/** One tier of the supporters list. The key column is wider than `Term`'s
 *  4.5rem because `supporter` does not fit in it. With no names given the row
 *  still renders — an empty tier is part of the record, not a gap. */
function SponsorRow({ tier, children }: { tier: string; children?: ReactNode }) {
    return (
        <li className="grid gap-x-5 border-b border-rule py-4 sm:grid-cols-[7rem_minmax(0,1fr)]">
            <span className="rq-mono">{tier}</span>
            {children ? (
                <span className="rq-body min-w-0">{children}</span>
            ) : (
                <span className="rq-note" aria-label="none yet">
                    &mdash;
                </span>
            )}
        </li>
    );
}

export default function Home() {
    return (
        <div className="min-h-screen">
            {/* One straight column. The asymmetric offsets and the bleed are gone —
          the poster is carried by type, rules and the flood, not by the grid. */}
            <Column>
                {/* The wordmark scrolls rather than navigates here; everywhere
                    else it is a link home. */}
                <SiteHeader homeHref="#top" />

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
                    {/* --- Three ways in ------------------------------------------ */}
                    <section aria-labelledby="ways-title">
                        <SectionTab>three ways in</SectionTab>
                        <h2 id="ways-title" className="rq-plate-title mt-3">
                            Whatever writes it, we take it
                        </h2>
                        <p className="rq-body mt-4 max-w-[52ch]">
                            All three run alongside your code, not on the Raqeebah server, and
                            all three send the same thing the same way: an HTTP POST carrying
                            text, authenticated with the service&rsquo;s own API key,
                            HMAC-signed and bounded by an expiry window.
                        </p>

                        <dl className="mt-8 border-t-[3px] border-ink">
                            <Term term="run" heading="Wrap a process">
                                Raqeebah starts it, stays with it, and broadcasts everything it
                                writes.
                                <Code>raqeebah run [project] [process] python app.py</Code>
                            </Term>
                            <Term term="watch" heading="Follow a file">
                                Report changes to a text file as they happen, without touching
                                the program that writes it.
                                <Code>raqeebah watch [project] [process] file.txt</Code>
                            </Term>
                            <Term term="sdk" heading="Send from your code">
                                From the Rust, Python or Node.js SDK. Wrap a function and each
                                tracker records its initiation, its execution and whether it
                                succeeded — or attach once at startup to Python&rsquo;s{" "}
                                <Mono>logging</Mono> or Node&rsquo;s <Mono>winston</Mono> and{" "}
                                <Mono>pino</Mono>, and every call through that logger is
                                captured and tagged.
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
                    <p className="rq-note mt-8 max-w-[58ch]">
                        Each step in full, plus the HTTP API, search and chain
                        verification, is in{" "}
                        <Link href="/docs" className="rq-link underline">
                            the documentation
                        </Link>
                        .
                    </p>
                </section>

                {/* --- Support ---------------------------------------------------- */}
                <section aria-labelledby="support-title" className="mt-24">
                    <SectionTab>support</SectionTab>
                    <h2 id="support-title" className="rq-plate-title mt-3">
                        Back the work
                    </h2>
                    <p className="rq-body mt-4 max-w-[58ch]">
                        Raqeebah is free, self-hosted and MIT licensed, and it stays that
                        way. Patreon is how the time spent on it is funded. Every tier and
                        what it includes is listed there.
                    </p>
                    <div className="mt-8">
                        <PatreonBadge />
                    </div>

                    {/* Highest tier first — these are the names promised the most
                        prominence. Hardcoded on purpose: add a name between the
                        tags and it appears. */}
                    <ul className="mt-12 list-none border-t-[3px] border-ink p-0">
                        <SponsorRow tier="gold" />
                        <SponsorRow tier="silver" />
                        <SponsorRow tier="bronze" />
                        <SponsorRow tier="supporter" />
                    </ul>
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

                <SiteFooter />
            </Column>
        </div>
    );
}
