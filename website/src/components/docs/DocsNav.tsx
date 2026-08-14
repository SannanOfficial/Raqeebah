import Link from "next/link";

import { docsNav, type DocSlug } from "@/lib/docs";

/**
 * A ruled column, not a widget.
 *
 * No disclosure, no state, no client component: a `<nav>` of anchors that
 * happens to know which one you are on, because the page told it. Below `lg` it
 * sits above the article and the page is back to one straight column.
 *
 * The nav is a grid item and grid items stretch, so the right-hand rule runs
 * the full height of the row — a real column edge rather than a stub. It is
 * deliberately not sticky: a sticky item cannot stretch, and the motion budget
 * has exactly three entries.
 */
export default function DocsNav({ current }: { current: DocSlug }) {
  return (
    <nav
      aria-label="Documentation"
      className="border-b-[3px] border-ink pb-10 lg:border-b-0 lg:border-r-[3px] lg:pr-8 lg:pb-0"
    >
      {docsNav.map((group) => (
        <div key={group.name} className="mt-8 first:mt-0">
          <p className="rq-tab" style={{ color: "var(--rq-muted)" }}>
            {group.name}
          </p>
          <ul className="mt-3 list-none border-t-[3px] border-ink p-0 sm:grid sm:grid-cols-2 sm:gap-x-8 lg:block">
            {group.entries.map((entry) => {
              const here = entry.slug === current;
              return (
                <li key={entry.slug} className="min-w-0">
                  <Link
                    href={entry.href}
                    aria-current={here ? "page" : undefined}
                    className={here ? "rq-nav-item rq-on-flood" : "rq-nav-item"}
                  >
                    {entry.label}
                  </Link>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}
