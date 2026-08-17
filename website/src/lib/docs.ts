import type { Metadata } from "next";

/**
 * One registry behind the sidebar, the page headers and the metadata.
 *
 * A documentation page cannot know which link in the nav is itself — a server
 * layout has no pathname, and reaching for one would make the sidebar a client
 * component for the sake of a highlight. So each page names its own slug, and
 * everything else about it is looked up here. Adding a page means adding a row
 * and a route; nothing else has to be kept in step.
 */
export type DocEntry = {
  slug: string;
  href: string;
  /** In the sidebar. */
  label: string;
  /** The flood tab above the page heading. */
  tab: string;
  heading: string;
  lede: string;
  /** In the browser tab, before the site name. */
  title: string;
  description: string;
};

export const docsNav = [
  {
    name: "documentation",
    entries: [
      {
        slug: "overview",
        href: "/docs",
        label: "Start here",
        tab: "docs",
        heading: "WHAT YOU ARE STANDING UP",
        lede: "Four pieces, and the order to bring them up in. Read this once and the rest of these pages become reference.",
        title: "Documentation",
        description:
          "How the Raqeebah server, dashboard, CLI and SDK fit together, and the order to stand them up in.",
      },
      {
        slug: "concepts",
        href: "/docs/concepts",
        label: "Runs and events",
        tab: "concepts",
        heading: "HOW TO READ A RUN",
        lede: "Everything Raqeebah stores is an event, and every event belongs to a run. Two ideas, and the whole model follows from them.",
        title: "Runs and events",
        description:
          "Runs, event statuses, how an outcome is derived rather than stored, and what a stored event carries.",
      },
      {
        slug: "server",
        href: "/docs/server",
        label: "Running the server",
        tab: "server",
        heading: "STANDING UP THE SERVER",
        lede: "A binary, a PostgreSQL database and a schema you apply yourself. Everything else has a default that works.",
        title: "Running the server",
        description:
          "Install the Raqeebah server, apply its migrations, bootstrap the first superadmin, and the full environment reference.",
      },
      {
        slug: "cli",
        href: "/docs/cli",
        label: "The CLI",
        tab: "cli",
        heading: "WRAPPING WHAT YOU ALREADY RUN",
        lede: "Put raqeebah run in front of a command, or point raqeebah watch at a file. Nothing about the program being watched has to change.",
        title: "The CLI",
        description:
          "Install the Raqeebah CLI, point it at a server, and wrap a process or follow a file. Every subcommand and flag.",
      },
      {
        slug: "sdk",
        href: "/docs/sdk",
        label: "The Rust SDK",
        tab: "sdk",
        heading: "SENDING FROM INSIDE YOUR PROGRAM",
        lede: "Called from within the work, the SDK knows what it was measuring — so it asserts success or failure outright, where a wrapper can only report an exit code.",
        title: "The Rust SDK",
        description:
          "Add the Rust SDK, track a function, attach a tracing or log hook, and run the six demos in the repository.",
      },
      {
        slug: "node",
        href: "/docs/node",
        label: "The Node SDK",
        tab: "node",
        heading: "THE SAME SDK, IN TYPESCRIPT",
        lede: "Same surface, same guarantees, same bytes on the wire as the Rust SDK — down to the buffer file, which either one can pick up where the other left it.",
        title: "The Node SDK",
        description:
          "Add the Node.js and TypeScript SDK, track a function, attach a pino or winston hook, and run the five demos in the repository.",
      },
      {
        slug: "python",
        href: "/docs/python",
        label: "The Python SDK",
        tab: "python",
        heading: "THE SAME SDK, SYNCHRONOUS",
        lede: "The half of the design that was already blocking and thread-based, in the language that wants it that way — and the same bytes on the wire as the other two.",
        title: "The Python SDK",
        description:
          "Add the Python SDK, track a function or a block, attach a logging handler, and run the four demos in the repository.",
      },
      {
        slug: "api",
        href: "/docs/api",
        label: "The HTTP API",
        tab: "http",
        heading: "SENDING EVENTS YOURSELF",
        lede: "No SDK for your language yet? This is everything you need to write one: the signature, the two ingest routes, and how to tell a retry from a rejection.",
        title: "The HTTP API",
        description:
          "The HMAC signing algorithm, the ingest endpoints, the error envelope and retry classification for the Raqeebah API.",
      },
      {
        slug: "search",
        href: "/docs/search",
        label: "Finding things",
        tab: "search",
        heading: "FINDING THE RUN THAT BROKE",
        lede: "Start with the message, narrow with metadata, narrow again with time. Then, if it is switched on, ask for events that mean the same thing.",
        title: "Finding things",
        description:
          "Full-text, substring and metadata search over Raqeebah events, cursor pagination, and optional similarity search.",
      },
      {
        slug: "integrity",
        href: "/docs/integrity",
        label: "Proving nothing changed",
        tab: "integrity",
        heading: "PROVING NOTHING CHANGED",
        lede: "Every service has its own hash chain, signed periodically. Verification is one request, and it answers about the record rather than about your trust in it.",
        title: "Proving nothing changed",
        description:
          "Hash chains, signed checkpoints, chain verification, the audit log, and redaction that removes content without breaking the proof.",
      },
      {
        slug: "access",
        href: "/docs/access",
        label: "Users and keys",
        tab: "access",
        heading: "WHO CAN SEE AND DO WHAT",
        lede: "Two credentials that never meet: a session for people, and a per-service API key that can do nothing but send events for that one service.",
        title: "Users and keys",
        description:
          "Roles and capabilities, project membership, sessions, service API keys and the bounds on signing in.",
      },
    ],
  },
  {
    name: "project",
    entries: [
      {
        slug: "contributing",
        href: "/docs/contributing",
        label: "Contributing",
        tab: "project",
        heading: "SENDING A CHANGE",
        lede: "One pull request, one thing. LLMs allowed, provided you have read what they wrote and can answer for it.",
        title: "Contributing",
        description:
          "What a good Raqeebah pull request looks like, the policy on LLM-assisted code, and the checks to run first.",
      },
    ],
  },
] as const satisfies readonly {
  name: string;
  entries: readonly DocEntry[];
}[];

/** Every slug that exists, so a page cannot name one that does not. */
export type DocSlug = (typeof docsNav)[number]["entries"][number]["slug"];

const bySlug = new Map<string, DocEntry>(
  docsNav.flatMap((group) => group.entries.map((e) => [e.slug, e])),
);

export function doc(slug: DocSlug): DocEntry {
  const entry = bySlug.get(slug);
  if (!entry) {
    throw new Error(`unknown documentation slug: ${slug}`);
  }
  return entry;
}

/**
 * A page's complete metadata.
 *
 * Not a `title.template` on the docs layout: a template applies to child
 * segments and never to the segment that declares it, so `/docs` itself would
 * have been the one page with the wrong title. `openGraph` is written out in
 * full because metadata merges shallowly per top-level key — setting only
 * `openGraph.title` would drop `siteName` with it.
 */
export function docMetadata(slug: DocSlug): Metadata {
  const d = doc(slug);
  const title = `${d.title} — Raqeebah`;

  return {
    title,
    description: d.description,
    alternates: { canonical: d.href },
    openGraph: {
      title,
      description: d.description,
      url: d.href,
      siteName: "Raqeebah",
      type: "article",
    },
  };
}
