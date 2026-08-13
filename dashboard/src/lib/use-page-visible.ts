"use client";

import { useSyncExternalStore } from "react";

function subscribe(onChange: () => void) {
  document.addEventListener("visibilitychange", onChange);
  return () => document.removeEventListener("visibilitychange", onChange);
}

function getSnapshot() {
  return document.visibilityState === "visible";
}

// The server has no page to look at, and returning `true` here would open a
// stream during hydration that the first client render then closes.
function getServerSnapshot() {
  return false;
}

/**
 * Whether the tab is in front.
 *
 * Read through `useSyncExternalStore` rather than copied into state by an
 * effect — the same shape as `use-mounted.ts` and the pause preference, and
 * what keeps it clear of `react-hooks/set-state-in-effect`.
 */
export function usePageVisible(): boolean {
  return useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
}
