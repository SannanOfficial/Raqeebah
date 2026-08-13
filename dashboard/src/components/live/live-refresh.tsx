"use client";

import { useEffect, useRef, useSyncExternalStore, useTransition } from "react";
import { useRouter } from "next/navigation";
import { PauseIcon, PlayIcon } from "lucide-react";

import { cn } from "@/lib/utils";
import { useEventStream } from "@/lib/live/use-event-stream";
import { usePageVisible } from "@/lib/use-page-visible";

/** Only reached while the stream is down. */
const FALLBACK_INTERVAL_MS = 15_000;

/**
 * A burst of separate ingest calls would otherwise be a burst of refreshes.
 * Trailing edge, so the last one wins and the reader sees one update.
 */
const COALESCE_MS = 750;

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

function getSnapshot() {
  try {
    return window.localStorage.getItem(STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

function getServerSnapshot() {
  return false;
}

/**
 * Keeps a list view current.
 *
 * The stream is the engine; the poll is what is left when the stream is down.
 * A project-wide subscriber is told only that something changed and how much,
 * never the records themselves — a list wants to re-render from the server,
 * not to have a thousand rows pushed into it.
 */
export function LiveRefresh({
  projectId,
  className,
}: {
  projectId: string;
  className?: string;
}) {
  const router = useRouter();
  const [isPending, startTransition] = useTransition();
  const paused = useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
  const visible = usePageVisible();

  const coalesce = useRef<ReturnType<typeof setTimeout> | null>(null);

  function refreshSoon() {
    if (coalesce.current) clearTimeout(coalesce.current);
    coalesce.current = setTimeout(() => {
      startTransition(() => router.refresh());
    }, COALESCE_MS);
  }

  const status = useEventStream({
    projectId,
    enabled: !paused && visible,
    onTally: refreshSoon,
    onDesync: refreshSoon,
  });

  const live = status === "open";

  useEffect(() => {
    return () => {
      if (coalesce.current) clearTimeout(coalesce.current);
    };
  }, []);

  // The old poll, kept for exactly the window where the stream is not
  // carrying anything. When it is healthy this never fires.
  useEffect(() => {
    if (paused || live) return;

    const id = setInterval(() => {
      if (document.visibilityState !== "visible") return;
      startTransition(() => router.refresh());
    }, FALLBACK_INTERVAL_MS);

    return () => clearInterval(id);
  }, [paused, live, router]);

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
          isPending ? "bg-flood" : live ? "bg-success" : "bg-rule",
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
        {paused ? "Paused" : live ? "Live" : "Polling"}
      </button>
    </div>
  );
}
