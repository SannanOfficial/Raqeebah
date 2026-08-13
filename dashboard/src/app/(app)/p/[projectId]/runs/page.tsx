import type { Metadata } from "next";
import Link from "next/link";
import type { Route } from "next";

import { Badge } from "@/components/ui/badge";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { EmptyState } from "@/components/data/empty-state";
import { ErrorPanel } from "@/components/data/error-panel";
import { Timestamp } from "@/components/data/timestamp";
import { LiveRefresh } from "@/components/live/live-refresh";
import { RunFiltersBar } from "./run-filters";
import { listServices, tryListRuns } from "@/lib/api/resources";
import {
  encodeSetFilter,
  parseRunFilters,
  rangeToFrom,
} from "@/lib/query/filters";
import {
  OUTCOME_LABEL,
  OUTCOME_VARIANT,
  formatCount,
  formatDuration,
} from "@/lib/format";

export const metadata: Metadata = { title: "Runs" };

export default async function RunsPage({
  params,
  searchParams,
}: PageProps<"/p/[projectId]/runs">) {
  const { projectId } = await params;
  const filters = parseRunFilters(await searchParams);

  const [services, page] = await Promise.all([
    listServices(projectId),
    tryListRuns({
      project_id: projectId,
      ...encodeSetFilter("service_id", filters.service),
      ...encodeSetFilter("outcome", filters.outcome),
      search: filters.search,
      metadata: filters.metadata,
      from: rangeToFrom(filters.range),
      time_source: filters.time_source,
      limit: filters.limit,
    }),
  ]);

  const serviceNames = new Map(services.map((s) => [s.id, s.process_name]));

  return (
    <main className="flex-1 px-4 py-5">
      <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Runs</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Events grouped by the run that produced them.
          </p>
        </div>
        <LiveRefresh projectId={projectId} />
      </div>

      <RunFiltersBar services={services} filters={filters} />

      {!page.ok ? (
        <ErrorPanel
          className="mt-4"
          title="Could not load runs"
          code={page.code}
          message={page.message}
        />
      ) : page.data.runs.length === 0 ? (
        <EmptyState
          className="mt-4"
          title="No runs in this window"
          description="Nothing matched. Widen the range or clear a filter."
        />
      ) : (
        <div className="mt-4 overflow-x-auto border border-rule">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Run</TableHead>
                <TableHead className="w-36">Service</TableHead>
                <TableHead className="w-40">Outcome</TableHead>
                <TableHead className="w-20 text-right">Events</TableHead>
                <TableHead className="w-24 text-right">Duration</TableHead>
                <TableHead className="w-44">Last event</TableHead>
                <TableHead className="w-20" />
              </TableRow>
            </TableHeader>
            <TableBody>
              {page.data.runs.map((run) => (
                <TableRow
                  key={`${run.service_id}-${run.run_id}`}
                  className="hover:bg-surface"
                >
                  <TableCell className="max-w-0">
                    <Link
                      href={
                        `/p/${projectId}/runs/${encodeURIComponent(run.run_id)}` as Route
                      }
                      className="rq-data block truncate text-xs underline decoration-rule underline-offset-4 hover:decoration-flood"
                    >
                      {run.run_id}
                    </Link>
                  </TableCell>

                  <TableCell className="text-xs">
                    {serviceNames.get(run.service_id) ?? (
                      <span className="text-muted-foreground">unknown</span>
                    )}
                  </TableCell>

                  <TableCell>
                    <Badge variant={OUTCOME_VARIANT[run.outcome]}>
                      {OUTCOME_LABEL[run.outcome]}
                    </Badge>
                  </TableCell>

                  <TableCell className="rq-data text-right text-xs text-muted-foreground">
                    {formatCount(run.event_count)}
                  </TableCell>

                  <TableCell className="rq-data text-right text-xs text-muted-foreground">
                    {/* Only meaningful once a run has ended; an open run's
                        span is just "so far", which would read as a duration
                        it does not have. */}
                    {run.outcome === "open"
                      ? "—"
                      : formatDuration(run.first_event_at, run.last_event_at)}
                  </TableCell>

                  <TableCell className="text-xs text-muted-foreground">
                    <Timestamp value={run.last_event_at} />
                  </TableCell>

                  <TableCell>
                    {/* The run id goes to the terminal, which shows output but
                        no per-event record. This goes to the table, where a row
                        expands and each event has a permalink. */}
                    <Link
                      href={
                        `/p/${projectId}/events?run=${encodeURIComponent(run.run_id)}` as Route
                      }
                      className="rq-label text-[0.625rem] whitespace-nowrap underline decoration-rule underline-offset-4 hover:decoration-flood"
                    >
                      events
                    </Link>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      )}

      {page.ok && page.data.runs.length > 0 ? (
        <p className="mt-3 text-xs text-muted-foreground">
          {formatCount(page.data.runs.length)} shown
          {page.data.next_cursor ? " · more available, narrow the range" : ""}
        </p>
      ) : null}
    </main>
  );
}
