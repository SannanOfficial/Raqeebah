"use client";

import {
  Fragment,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useRouter } from "next/navigation";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { formatClock, formatDay, formatLagMs, plural } from "@/lib/format";
import { toSearchParams, type UrlParams } from "@/lib/query/filters";
import { useEventStream } from "@/lib/live/use-event-stream";
import { useMounted } from "@/lib/use-mounted";
import { usePageVisible } from "@/lib/use-page-visible";
import type { EventPage, EventRecord } from "@/lib/api/types";

/**
 * A run or a service read as the log it was.
 *
 * The black panel holds nothing but what the service sent — no badges, no
 * truncation, no reformatting. Everything the dashboard knows *about* a record
 * lives in the gutter to its left, on the page's own ground. Keeping the two
 * apart is the whole point: a reader has to be able to tell, at a glance, what
 * came from the process and what came from us.
 */
export function EventTerminal({
  projectId,
  initial,
  query,
  emptyLabel,
  liveScope,
  className,
  fill = false,
}: {
  projectId: string;
  initial: EventPage;
  /** The `/api/events` filter that produced `initial`, for paging. */
  query: UrlParams;
  emptyLabel: string;
  /** Narrows the live stream to this panel. Omitted, nothing is pushed. */
  liveScope?: { runId?: string; serviceId?: string };
  className?: string;
  /** Take the height the parent gives instead of capping at 70vh. */
  fill?: boolean;
}) {
  const router = useRouter();
  const visible = usePageVisible();
  const [older, setOlder] = useState<EventRecord[][]>([]);
  const [live, setLive] = useState<EventRecord[]>([]);
  const [cursor, setCursor] = useState(initial.next_cursor);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const mounted = useMounted();
  const scroller = useRef<HTMLDivElement>(null);
  const sentinel = useRef<HTMLDivElement>(null);

  /** Set just before a prepend, so the view can be pinned across it. */
  const anchor = useRef<{ height: number; top: number } | null>(null);
  const atBottom = useRef(true);

  /**
   * Synchronous re-entrancy guard.
   *
   * `loading` is the rendered state and does not update until React commits, so
   * two observer notifications in the same tick both read it as false. This
   * flips on the line the fetch starts.
   */
  const inFlight = useRef(false);

  const rows = useMemo(() => {
    const seen = new Set<string>();
    const merged: EventRecord[] = [];
    for (const event of [initial.events, ...older, live].flat()) {
      if (seen.has(event.id)) continue;
      seen.add(event.id);
      merged.push(event);
    }

    /**
     * Oldest first, like a log file.
     *
     * Sorted rather than simply reversed. The server orders by time and breaks
     * ties on a random uuid, and a batch of lines written in one transaction
     * shares a receipt time exactly — so the arrival order alone would scramble
     * a stack trace. `sequence_number` is the chain's own order and is
     * authoritative within a service, which is what makes it the tie-break.
     */
    return merged.sort(
      (a, b) =>
        Date.parse(a.timestamp) - Date.parse(b.timestamp) ||
        a.sequence_number - b.sequence_number,
    );
  }, [initial.events, older, live]);

  // Opens at the newest line, the way a terminal is already scrolled when you
  // look at it.
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;

    const toBottom = () => {
      element.scrollTop = element.scrollHeight;
    };
    toBottom();

    // The terminal face swaps in after first paint and every line rewraps, so
    // the jump above lands short of the end. Repeat once it has settled —
    // unless the reader has already scrolled somewhere themselves.
    document.fonts?.ready.then(() => {
      if (atBottom.current) toBottom();
    });
  }, []);

  /**
   * Newly arrived events extend the bottom; earlier ones are prepended and must
   * not move what the reader is looking at.
   *
   * Keyed on `older.length` as well as the row count. A fetched page can be
   * empty, or be eliminated entirely by the dedupe when live refresh has
   * already replaced page one — the row count then does not change, this never
   * runs, and the stale anchor gets applied to some later commit instead,
   * throwing the view a long way down.
   */
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;

    if (anchor.current) {
      element.scrollTop =
        element.scrollHeight - anchor.current.height + anchor.current.top;
      anchor.current = null;
      return;
    }

    if (atBottom.current) element.scrollTop = element.scrollHeight;
  }, [rows.length, older.length]);

  async function loadOlder() {
    if (!cursor || inFlight.current) return;
    inFlight.current = true;
    setLoading(true);
    setError(null);

    const params = toSearchParams(
      query,
      new URLSearchParams({ project_id: projectId, cursor }),
    );

    try {
      const response = await fetch(`/api/events?${params}`, {
        cache: "no-store",
      });
      const body = await response.json();

      if (!response.ok) {
        setError(body?.message ?? "Could not load earlier events.");
        return;
      }

      // Captured here rather than before the fetch, and in the same
      // synchronous block as the prepend: a live record arriving mid-fetch
      // would otherwise consume the anchor for its own commit, leaving the
      // real prepend to jump the view.
      const page = body as EventPage;
      const element = scroller.current;
      if (element) {
        anchor.current = {
          height: element.scrollHeight,
          top: element.scrollTop,
        };
      }
      setOlder((previous) => [...previous, page.events]);
      setCursor(page.next_cursor);
    } catch {
      setError("Could not reach the server.");
    } finally {
      inFlight.current = false;
      setLoading(false);
    }
  }

  const requestOlder = useEffectEvent(() => {
    void loadOlder();
  });

  /**
   * Reaching the top loads the page before it.
   *
   * The observer is rebuilt rather than kept alive, and that is what makes
   * paging continue: after a prepend the sentinel was visible before and is
   * visible after, so a persistent observer sees no *change* and never fires
   * again. A fresh one always delivers an initial observation.
   *
   * `error` is in the arming policy for a reason — without it a failed fetch
   * leaves the sentinel on screen with the cursor unchanged, and the retry
   * loop runs against a server that just failed. Recovery is the button.
   */
  useEffect(() => {
    const root = scroller.current;
    const target = sentinel.current;
    if (!root || !target) return;
    if (!cursor || loading || error) return;

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) requestOlder();
      },
      { root, rootMargin: "150px 0px 0px 0px", threshold: 0 },
    );

    observer.observe(target);
    return () => observer.disconnect();
  }, [cursor, loading, error]);

  useEventStream({
    projectId,
    serviceId: liveScope?.serviceId,
    runId: liveScope?.runId,
    enabled: Boolean(liveScope) && visible,
    onRecords: (records) => setLive((previous) => [...previous, ...records]),
    // Anything missed means the buffer can no longer be trusted to be
    // complete. The server's page becomes the truth again and the buffer
    // starts clean, which is also what stops it growing without bound over a
    // long session.
    onDesync: () => {
      setLive([]);
      router.refresh();
    },
  });

  // Computed up front and read by index. Carrying a `lastDay` through the map
  // would be a mutation during render, which is exactly the pattern React 19
  // rejects — and it would misbehave the moment a render is interrupted.
  const days = rows.map((event) => formatDay(event.timestamp, mounted));

  return (
    <div className={cn(fill && "flex h-full min-w-0 flex-col", className)}>
      <p className="mb-2 text-right text-xs text-muted-foreground">
        {plural(rows.length, "record")} loaded
      </p>

      <div
        ref={scroller}
        onScroll={(event) => {
          const el = event.currentTarget;
          atBottom.current =
            el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
        // Native scroll anchoring compensates for content inserted above the
        // viewport too, and lands after the layout effect that already did it.
        className={cn(
          "overflow-auto border border-rule [overflow-anchor:none]",
          fill ? "min-h-0 flex-1" : "max-h-[70vh]",
        )}
      >
        <div ref={sentinel} aria-hidden className="h-px w-full" />

        <div className="flex h-8 items-center justify-center gap-2 border-b border-rule bg-surface px-3">
          {error ? (
            <>
              <span className="rq-label text-[0.625rem] text-danger">
                Could not load earlier
              </span>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void loadOlder()}
              >
                Retry
              </Button>
            </>
          ) : (
            <span
              role="status"
              className="rq-label text-[0.625rem] text-muted-foreground"
            >
              {!cursor
                ? "Beginning of the record"
                : loading
                  ? "Loading earlier…"
                  : "↑ earlier"}
            </span>
          )}
        </div>

        {rows.length === 0 ? (
          <p className="px-3 py-6 text-center text-sm text-muted-foreground">
            {emptyLabel}
          </p>
        ) : (
          // `auto 1fr`, with every right-hand cell on the same fixed ground and
          // no row gap: the black reads as one uninterrupted slab while each
          // record still shares a grid row with its own times, so the gutter
          // stays aligned however far a line wraps.
          <div className="grid grid-cols-[auto_1fr] items-stretch">
            <div aria-hidden />
            <div className="h-3 bg-term-ground" />

            {rows.map((event, index) => (
              <Fragment key={event.id}>
                {index === 0 || days[index] !== days[index - 1] ? (
                  // A row of its own rather than a line inside the record, so
                  // every record's times stay level with its own first line.
                  <>
                    <div className="border-t border-rule px-3 pt-2 pb-0.5">
                      <p className="rq-label text-[0.625rem]">{days[index]}</p>
                    </div>
                    <div className="border-t border-[#26262b] bg-term-ground" />
                  </>
                ) : null}
                <Record event={event} local={mounted} />
              </Fragment>
            ))}

            <div aria-hidden />
            <div className="h-3 bg-term-ground" />
          </div>
        )}
      </div>

      {error ? (
        <p role="alert" className="mt-2 text-sm text-danger">
          {error}
        </p>
      ) : null}
    </div>
  );
}

function Record({ event, local }: { event: EventRecord; local: boolean }) {
  const lag = Date.parse(event.created_at) - Date.parse(event.timestamp);

  /**
   * A lifecycle event printed nothing, so nothing is printed for it. A
   * tombstoned one did print something and it was destroyed — leaving that cell
   * blank would say the process was silent, which is a different claim about
   * the record.
   */
  const lifecycle = !event.tombstoned && event.message === null;

  return (
    // `contents` keeps both cells as direct children of the grid — the wrapper
    // draws no box — while still being their ancestor, which is what lets one
    // hover light up a line and its times together.
    <div className="group/row contents">
      <div className="rq-data border-r border-rule px-3 py-0.5 text-[0.6875rem] leading-relaxed text-muted-foreground transition-colors group-hover/row:bg-surface">
        <p className="whitespace-nowrap">
          {lifecycle ? (
            <span
              className={cn(
                "rq-label mr-2 text-[0.5625rem]",
                event.status === "success" && "text-success",
                event.status === "failure" && "text-danger",
                event.status === "init" && "text-ink",
              )}
            >
              {event.status}
            </span>
          ) : null}
          <span className="rq-label mr-2 text-[0.5625rem]">sent</span>
          {formatClock(event.timestamp, local)}
        </p>
        <p className="whitespace-nowrap">
          <span className="rq-label mr-2 text-[0.5625rem]">rcvd</span>
          {formatClock(event.created_at, local)}
          <span className="ml-2 opacity-70">
            {Number.isNaN(lag) ? "" : formatLagMs(lag)}
          </span>
        </p>
        {event.line_count > 1 ? (
          <p className="mt-0.5 opacity-70">{plural(event.line_count, "line")}</p>
        ) : null}
      </div>

      <div className="rq-terminal bg-term-ground px-4 py-0.5 text-xs leading-relaxed text-term-text transition-colors group-hover/row:bg-term-hover">
        {event.tombstoned ? (
          <p className="text-term-danger italic">[content redacted]</p>
        ) : event.message !== null ? (
          // Verbatim, wrapped rather than clipped. A log line that has been cut
          // is a log line that cannot be relied on.
          <pre className="rq-terminal whitespace-pre-wrap break-words">
            {event.message}
          </pre>
        ) : null}
      </div>
    </div>
  );
}
