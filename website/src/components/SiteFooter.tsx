import Link from "next/link";

import { site } from "@/lib/site";

export default function SiteFooter() {
  return (
    <footer className="rq-rule mt-20 flex flex-col gap-3 py-8 sm:flex-row sm:items-center sm:justify-between">
      <p className="rq-mono" style={{ color: "var(--rq-muted)" }}>
        {site.license} licensed · © 2026 {site.author}
      </p>
      <nav className="rq-mono flex items-center gap-4 sm:gap-5">
        <Link href="/docs" className="rq-link">
          docs
        </Link>
        <Link href="/docs/contributing" className="rq-link">
          contributing
        </Link>
        <a href={site.repo} className="rq-link" target="_blank" rel="noreferrer">
          source <span aria-hidden>↗</span>
        </a>
      </nav>
    </footer>
  );
}
