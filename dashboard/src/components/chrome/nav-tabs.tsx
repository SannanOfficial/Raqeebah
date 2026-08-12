"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import type { Route } from "next";

import { cn } from "@/lib/utils";

export interface NavTab {
  href: Route;
  label: string;
  /**
   * Match the path exactly rather than by prefix.
   *
   * An index tab like `/p/123` is a prefix of every sibling, so without this
   * it lights up on all of them and two tabs read as selected at once.
   */
  exact?: boolean;
}

/**
 * The active tab is marked by a flood rule beneath it, not by flood text.
 *
 * Flood reaches only 3.6:1 on the dark ground, which is fine for a rule but
 * fails as small text. Colouring the label would make the *selected* item the
 * hardest one to read.
 */
export function NavTabs({ tabs }: { tabs: NavTab[] }) {
  const pathname = usePathname();

  return (
    <nav className="flex gap-0.5 overflow-x-auto px-3">
      {tabs.map((tab) => {
        const active = tab.exact
          ? pathname === tab.href
          : pathname === tab.href || pathname.startsWith(`${tab.href}/`);
        return (
          <Link
            key={tab.href}
            href={tab.href}
            aria-current={active ? "page" : undefined}
            className={cn(
              "rq-label -mb-px border-b-2 px-2.5 py-2 text-[0.625rem] whitespace-nowrap transition-colors",
              active
                ? "border-flood text-ink"
                : "border-transparent text-muted-foreground hover:text-ink",
            )}
          >
            {tab.label}
          </Link>
        );
      })}
    </nav>
  );
}
