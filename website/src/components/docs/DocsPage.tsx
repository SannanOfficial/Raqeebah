import type { ReactNode } from "react";

import DocsNav from "@/components/docs/DocsNav";
import { doc, type DocSlug } from "@/lib/docs";

/**
 * The two-column documentation shell.
 *
 * This lives in the page rather than in `docs/layout.tsx` because the layout
 * cannot know which page is rendering inside it — `usePathname` is client-only,
 * and a layout's params reach only as far as its own segment. Passing the slug
 * from the page keeps the nav on the server and lets it set `aria-current`.
 *
 * Two columns at `lg` and above is the one scoped exception to the site's
 * straight column, and both columns still start at the container edge: no
 * offsets, no bleed.
 */
export default function DocsPage({
  slug,
  children,
}: {
  slug: DocSlug;
  children: ReactNode;
}) {
  const d = doc(slug);

  return (
    <div className="rq-rule mt-6 grid gap-10 pt-10 lg:grid-cols-[13rem_minmax(0,1fr)] lg:gap-14">
      <DocsNav current={slug} />

      {/* `min-w-0` is load-bearing. Without it a wide <pre> in this grid item
          widens the column instead of scrolling, and the whole page scrolls
          sideways with it. */}
      <article className="min-w-0">
        <span className="rq-tab rq-plate-tab">{d.tab}</span>
        <h1 className="rq-plate-title mt-3">{d.heading}</h1>
        <p className="rq-sub mt-5 max-w-[56ch]">{d.lede}</p>
        <div className="mt-12">{children}</div>
      </article>
    </div>
  );
}
