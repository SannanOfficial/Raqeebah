import type { ReactNode } from "react";

/* --- Moved from page.tsx, unchanged --------------------------------------- */

export function SectionTab({ children }: { children: ReactNode }) {
  return <span className="rq-tab rq-plate-tab">{children}</span>;
}

export function Mono({ children }: { children: ReactNode }) {
  return <code className="rq-mono">{children}</code>;
}

/** One command, with the prompt. For anything longer, use `CodeBlock`. */
export function Code({ children }: { children: ReactNode }) {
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

export function Term({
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

export function Step({ n, children }: { n: string; children: ReactNode }) {
  return (
    <li className="grid gap-x-5 border-b border-rule py-4 sm:grid-cols-[4.5rem_minmax(0,1fr)]">
      <span className="rq-mono rq-plate-tab h-fit w-fit px-2 py-0.5">{n}</span>
      <span className="rq-body">{children}</span>
    </li>
  );
}

/* --- Added for the documentation ------------------------------------------ */

/**
 * Several lines of Rust, SQL, TOML or shell.
 *
 * Deliberately `border-2` and not the 3px frame with a flood tab: that
 * combination is the `Plate`, and the `Plate` means "the one interactive
 * thing". A sample must not borrow that signal.
 *
 * Scrolls inside its own frame, and is focusable like `Code`, so a keyboard
 * reader can reach a line that runs off to the right.
 */
export function CodeBlock({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="mt-4 border-2 border-ink">
      <div
        className="rq-tab border-b-2 border-ink px-3 py-1.5"
        style={{ color: "var(--rq-muted)" }}
      >
        {label}
      </div>
      <pre
        tabIndex={0}
        role="group"
        aria-label={label}
        className="rq-mono overflow-x-auto px-3 py-3"
      >
        <code>{children}</code>
      </pre>
    </div>
  );
}

/**
 * A reference row: a name and what it does.
 *
 * `Term`'s key column is 4.5rem, which is right for `cron` and `watch` and a
 * horizontal-scroll bug the moment it meets
 * `LOGIN_GLOBAL_ATTEMPTS_PER_SECOND`. This one gives the name real width and
 * lets it break.
 */
export function Ref({
  name,
  meta,
  children,
}: {
  name: string;
  meta?: string;
  children: ReactNode;
}) {
  return (
    <div className="grid gap-x-6 gap-y-1 border-b border-rule py-4 md:grid-cols-[minmax(0,17rem)_minmax(0,1fr)]">
      <dt className="min-w-0">
        <span className="rq-mono wrap-break-word">{name}</span>
        {meta ? (
          <span
            className="rq-mono mt-1 block"
            style={{ color: "var(--rq-muted)" }}
          >
            {meta}
          </span>
        ) : null}
      </dt>
      <dd className="rq-note m-0 min-w-0">{children}</dd>
    </div>
  );
}

/** A list of reference rows. */
export function Refs({ children }: { children: ReactNode }) {
  return <dl className="mt-8 border-t-[3px] border-ink">{children}</dl>;
}

/**
 * A mark on a heading — `internal`, `experimental`. Ink, not flood: the flood
 * is reserved for section tabs and the current page.
 */
export function Badge({ children }: { children: ReactNode }) {
  return <span className="rq-badge">{children}</span>;
}

/**
 * The things that are easy to get wrong.
 *
 * Flood on a rule is allowed and flood as small-text colour is not, so the
 * colour goes on the left edge and the text stays ink.
 */
export function Aside({ children }: { children: ReactNode }) {
  return (
    <div className="rq-note mt-6 border-l-[3px] border-flood py-1 pl-4">
      {children}
    </div>
  );
}

/**
 * A section within a documentation page.
 *
 * The 3px rule above is the division, in the same language as the rest of the
 * site, and `.rq-doc-heading` keeps it a clear step below the page heading.
 *
 * Every section is identical, including the first. This once carried
 * `first:border-t-0 first:pt-0` and produced a rule welded to the heading with
 * no gap: Tailwind v4 emits its utilities inside a cascade layer, and `.rq-rule`
 * is unlayered, so `border-t-0` lost to it — while `pt-0`, which had no
 * unlayered rival, won. Half an override is worse than none. If a section ever
 * does need to drop the rule, drop `rq-rule` itself rather than trying to
 * cancel it with a utility.
 */
export function Section({
  id,
  title,
  children,
}: {
  id: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <section aria-labelledby={`${id}-title`} className="rq-rule mt-14 pt-8">
      <h2 id={`${id}-title`} className="rq-doc-heading">
        {title}
      </h2>
      <div className="mt-6">{children}</div>
    </section>
  );
}

/** Body copy at a readable measure. */
export function P({ children }: { children: ReactNode }) {
  return <p className="rq-body mt-4 max-w-[64ch]">{children}</p>;
}

/** A wide table that must never widen the page. */
export function Scroll({ children }: { children: ReactNode }) {
  return <div className="mt-6 overflow-x-auto">{children}</div>;
}
