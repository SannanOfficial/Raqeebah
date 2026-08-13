import type { Metadata } from "next";

import { EventFiltersBar } from "./event-filters";
import { EventsTable } from "./events-table";
import { ErrorPanel } from "@/components/data/error-panel";
import { LiveRefresh } from "@/components/live/live-refresh";
import { getCapabilities, listServices, tryListEvents } from "@/lib/api/resources";
import { currentUser, can } from "@/lib/session";
import {
  encodeSetFilter,
  filterKey,
  parseEventFilters,
  rangeToFrom,
  MIN_SEARCH_LENGTH,
} from "@/lib/query/filters";

export const metadata: Metadata = { title: "Events" };

export default async function EventsPage({
  params,
  searchParams,
}: PageProps<"/p/[projectId]/events">) {
  const { projectId } = await params;
  const filters = parseEventFilters(await searchParams);

  // A search shorter than the server's minimum is rejected outright, so it is
  // dropped here and reported in the bar instead of throwing.
  const tooShort =
    (filters.search && filters.search.length < MIN_SEARCH_LENGTH) ||
    (filters.contains && filters.contains.length < MIN_SEARCH_LENGTH);

  const [services, page, user, capabilities] = await Promise.all([
    listServices(projectId),
    tryListEvents({
      project_id: projectId,
      ...encodeSetFilter("service_id", filters.service),
      ...encodeSetFilter("status", filters.status),
      run_id: filters.run_id,
      search: tooShort ? undefined : filters.search,
      contains: tooShort ? undefined : filters.contains,
      metadata: filters.metadata,
      from: rangeToFrom(filters.range),
      time_source: filters.time_source,
      limit: filters.limit,
    }),
    currentUser(),
    getCapabilities(),
  ]);

  // The row action is hidden rather than shown-and-broken when the server
  // cannot search by meaning.
  const similarity = capabilities.ok && capabilities.data.vector;

  return (
    <main className="flex-1 px-4 py-5">
      <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Events</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Every line, in the order the server recorded it.
          </p>
        </div>
        <LiveRefresh projectId={projectId} />
      </div>

      <EventFiltersBar
        services={services}
        filters={filters}
        tooShort={Boolean(tooShort)}
      />

      {page.ok ? (
        <EventsTable
          key={filterKey(filters)}
          projectId={projectId}
          similarity={similarity}
          initial={page.data}
          services={services}
          query={{
            ...encodeSetFilter("service", filters.service),
            ...encodeSetFilter("status", filters.status),
            run: filters.run_id,
            q: tooShort ? undefined : filters.search,
            contains: tooShort ? undefined : filters.contains,
            metadata: filters.metadata,
            range: filters.range,
            time: filters.time_source,
            limit: String(filters.limit),
          }}
          timeSource={filters.time_source}
          canTombstone={can.tombstoneEvent(user.role)}
        />
      ) : (
        <ErrorPanel
          title="Could not load events"
          code={page.code}
          message={page.message}
          className="mt-4"
        />
      )}
    </main>
  );
}
