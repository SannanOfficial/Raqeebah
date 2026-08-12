"use client";

import { useEffect, useSyncExternalStore, useTransition } from "react";
import { useRouter } from "next/navigation";
import { PauseIcon, PlayIcon } from "lucide-react";

import { cn } from "@/lib/utils";

const INTERVAL_MS = 15_000;
const STORAGE_KEY = "rq-live-paused";
const CHANGE_EVENT = "rq-live-change";

/**
 * The pause preference lives in localStorage, which is an external store —
 * so it is read through `useSyncExternalStore` rather than copied into state
 * by an effect. That is both the correct shape and what keeps this clear of
 * `react-hooks/set-state-in-effect`.
 *
 * It is deliberately not in the URL: searchParams describe the query, and a
 * shared link should not carry whether the sender happened to have polling
 * paused.
 */
function subscribe(onChange: () => void) {
  window.addEventListener(CHANGE_EVENT, onChange);
  window.addEventListener("storage", onChange);
  return () => {
    window.removeEventListener(CHANGE_EVENT, onChange);
    window.removeEventListener("storage", onChange);
  };
}

function getSnapshot(): boolean {
  try {
    return window.localStorage.getItem(STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

/** Must be a constant — it cannot read storage, and a fresh value would loop. */
function getServerSnapshot(): boolean {
  return false;
}

/**
 * Re-renders the page's server components on an interval.
 *
 * `router.refresh()` rather than a client-side refetch: it merges the new RSC
 * payload without discarding client state, so filter focus, scroll position,
 * expanded rows and any pages appended by "load more" all survive. Refetching
 * into a client store would mean duplicating every row renderer.
 */
export function LiveRefresh({ className }: { className?: string }) {
  const router = useRouter();
  const paused = useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
  const [isPending, startTransition] = useTransition();

  useEffect(() => {
    if (paused) return;

    const tick = () => {
      // A timer queued just before the tab hid can still fire, and refreshing
      // a hidden tab is pure waste.
      if (document.visibilityState !== "visible") return;
      startTransition(() => router.refresh());
    };

    let id = window.setInterval(tick, INTERVAL_MS);

    const onVisibility = () => {
      window.clearInterval(id);
      if (document.visibilityState === "visible") {
        // Catch up at once rather than making the reader wait out a full
        // interval on a view they have just come back to.
        tick();
        id = window.setInterval(tick, INTERVAL_MS);
      }
    };

    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [paused, router]);

  function toggle() {
    try {
      window.localStorage.setItem(STORAGE_KEY, paused ? "0" : "1");
    } catch {
      // Private mode; the dispatch below still updates this page.
    }
    window.dispatchEvent(new Event(CHANGE_EVENT));
  }

  return (
    <div className={cn("flex items-center gap-2", className)}>
      {/* A rule rather than a spinner: it reports the same thing without
          shifting anything around it. */}
      <span
        aria-hidden
        className={cn(
          "h-0.5 w-8 transition-colors",
          isPending ? "bg-flood" : "bg-rule",
        )}
      />
      <button
        type="button"
        onClick={toggle}
        aria-pressed={!paused}
        className="rq-label inline-flex items-center gap-1.5 border border-rule px-2 py-1 text-[0.625rem] text-muted-foreground transition-colors hover:border-ink hover:text-ink"
      >
        {paused ? (
          <PlayIcon className="size-3" aria-hidden />
        ) : (
          <PauseIcon className="size-3" aria-hidden />
        )}
        {paused ? "Paused" : "Live"}
      </button>
    </div>
  );
}
