"use client";

import { useMemo, useState } from "react";

import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { EmptyState } from "@/components/data/empty-state";
import { EventRow } from "./event-row";
import { toSearchParams, type UrlParams } from "@/lib/query/filters";
import type { EventPage, EventRecord, ServiceRecord, TimeSource } from "@/lib/api/types";

export function EventsTable({
  projectId,
  initial,
  services,
  query,
  timeSource,
  canTombstone,
  similarity,
}: {
  projectId: string;
  initial: EventPage;
  services: ServiceRecord[];
  query: UrlParams;
  timeSource: TimeSource;
  canTombstone: boolean;
  similarity: boolean;
}) {
  const [pages, setPages] = useState<EventRecord[][]>([]);
  const [cursor, setCursor] = useState(initial.next_cursor);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  /**
   * The upper bound, pinned when paging starts.
   *
   * Keyset pagination over a live head skips and repeats rows: events arriving
   * between page one and page two shift everything down, so page two starts
   * mid-way through content already shown. Freezing `to` at the moment the
   * reader first pages makes the result set stable for the rest of the walk.
   *
   * State rather than a ref because it is rendered — a ref read during render
   * is not tracked, so the "window pinned" note would not appear until some
   * unrelated update happened to redraw the row.
   */
  const [pinnedTo, setPinnedTo] = useState<string | null>(null);

  const serviceNames = useMemo(
    () => new Map(services.map((s) => [s.id, s.process_name])),
    [services],
  );

  // Live refresh replaces page one underneath us, so an event can arrive in
  // both the fresh page one and an already-appended page. Keyed by id, first
  // occurrence wins.
  const rows = useMemo(() => {
    const seen = new Set<string>();
    const merged: EventRecord[] = [];
    for (const event of [initial.events, ...pages].flat()) {
      if (seen.has(event.id)) continue;
      seen.add(event.id);
      merged.push(event);
    }
    return merged;
  }, [initial.events, pages]);

  async function loadMore() {
    if (!cursor || loading) return;
    setLoading(true);
    setError(null);

    // Computed locally as well as stored: setState is asynchronous, so reading
    // it back on the next line would still be null on the first click.
    const pinned = pinnedTo ?? new Date().toISOString();
    if (!pinnedTo) setPinnedTo(pinned);

    const params = toSearchParams(
      { ...query, to: pinned },
      new URLSearchParams({ project_id: projectId, cursor }),
    );

    try {
      const response = await fetch(`/api/events?${params}`, {
        cache: "no-store",
      });
      const body = await response.json();

      if (!response.ok) {
        setError(body?.message ?? "Could not load more events.");
        return;
      }

      const page = body as EventPage;
      setPages((previous) => [...previous, page.events]);
      setCursor(page.next_cursor);
    } catch {
      setError("Could not reach the server.");
    } finally {
      setLoading(false);
    }
  }

  if (rows.length === 0) {
    return (
      <EmptyState
        className="mt-4"
        title="No events in this window"
        description="Nothing matched. Widen the range or clear a filter — an empty register and a narrow filter look the same from here."
      />
    );
  }

  return (
    <div className="mt-4">
      <div className="overflow-x-auto border border-rule">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-44">
                {timeSource === "received" ? "Received" : "Time"}
              </TableHead>
              <TableHead className="w-36">Service</TableHead>
              <TableHead className="w-40">Run</TableHead>
              <TableHead className="w-16 text-right">Seq</TableHead>
              <TableHead className="w-24">Status</TableHead>
              <TableHead>Message</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.map((event) => (
              <EventRow
                key={event.id}
                event={event}
                serviceName={serviceNames.get(event.service_id)}
                timeSource={timeSource}
                canTombstone={canTombstone}
            projectId={projectId}
            similarity={similarity}
              />
            ))}
          </TableBody>
        </Table>
      </div>

      <div className="mt-3 flex items-center justify-between gap-3">
        <p className="text-xs text-muted-foreground">
          {rows.length} shown
          {pinnedTo ? (
            <>
              {" · "}
              <span title="Paging is pinned to the moment you first loaded more, so rows do not shift underneath you.">
                window pinned
              </span>
            </>
          ) : null}
        </p>

        {cursor ? (
          <Button variant="subtle" size="sm" onClick={loadMore} disabled={loading}>
            {loading ? "Loading…" : "Load more"}
          </Button>
        ) : (
          <p className="rq-label text-[0.625rem] text-muted-foreground">
            End of results
          </p>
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
