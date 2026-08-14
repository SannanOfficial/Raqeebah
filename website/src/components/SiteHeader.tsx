import Link from "next/link";

import ThemeToggle from "@/components/ThemeToggle";
import { site } from "@/lib/site";

/**
 * Shared by the landing page and every documentation page.
 *
 * `homeHref` exists because the landing page's own wordmark scrolls to the top
 * of the poster rather than navigating. `#top` normalises to the empty string,
 * which is why it stays a plain anchor without tripping
 * `@next/next/no-html-link-for-pages`; a real route has to be a `Link`.
 */
export default function SiteHeader({ homeHref = "/" }: { homeHref?: string }) {
  const home =
    homeHref === "/" ? (
      <Link href="/" className="rq-mono uppercase tracking-[0.18em]">
        Raqeebah
      </Link>
    ) : (
      <a href={homeHref} className="rq-mono uppercase tracking-[0.18em]">
        Raqeebah
      </a>
    );

  return (
    <header className="flex items-center justify-between gap-6 py-5">
      {home}
      <nav className="rq-mono flex items-center gap-4 sm:gap-5">
        <Link href="/docs" className="rq-link">
          docs
        </Link>
        <a href={site.repo} className="rq-link" target="_blank" rel="noreferrer">
          github <span aria-hidden>↗</span>
        </a>
        <ThemeToggle />
      </nav>
    </header>
  );
}
