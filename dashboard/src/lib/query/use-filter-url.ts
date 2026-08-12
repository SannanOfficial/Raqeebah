"use client";

import { useTransition } from "react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import type { Route } from "next";

import { encodeSetFilter, type SetFilter, type UrlParams } from "./filters";

/**
 * Writes filters into the URL.
 *
 * Filters live there so a view can be sent to someone else — the whole point
 * of a forensic query is that a second person can reproduce it. The cursor
 * deliberately stays out: it is keyset and forward-only, so a pasted cursor
 * means nothing to the recipient and goes stale as events arrive.
 */
export function useFilterUrl() {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const [pending, startTransition] = useTransition();

  function push(next: URLSearchParams) {
    const query = next.toString();
    startTransition(() => {
      // Cast: the path comes from usePathname, so it is by construction a real
      // route — typedRoutes just cannot prove it of a runtime string.
      router.replace((query ? `${pathname}?${query}` : pathname) as Route, {
        scroll: false,
      });
    });
  }

  /**
   * Every key named is rewritten from scratch — deleted first, then appended.
   * Setting a repeated key in place would leave the previous values behind and
   * union them with the new ones.
   */
  function apply(changes: UrlParams) {
    const next = new URLSearchParams(searchParams.toString());
    for (const [key, value] of Object.entries(changes)) {
      next.delete(key);
      if (value === undefined || value === "") continue;
      if (Array.isArray(value)) {
        for (const item of value) if (item !== "") next.append(key, item);
        continue;
      }
      next.append(key, value);
    }
    push(next);
  }

  /** Writes one set filter, clearing whichever of the pair is now unused. */
  function applySet(key: string, filter: SetFilter) {
    apply(encodeSetFilter(key, filter));
  }

  function clear(keys: string[]) {
    apply(Object.fromEntries(keys.map((key) => [key, undefined])));
  }

  function clearAll() {
    push(new URLSearchParams());
  }

  return { apply, applySet, clear, clearAll, pending };
}
