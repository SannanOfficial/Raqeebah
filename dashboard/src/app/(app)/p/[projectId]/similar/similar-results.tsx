import Link from "next/link";
import type { Route } from "next";

import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/data/empty-state";
import { EventMessage } from "@/components/data/event-detail";
import { STATUS_VARIANT, formatCount } from "@/lib/format";
import type { EventRecord, ServiceRecord, SimilarResponse } from "@/lib/api/types";
import { SimilarRow } from "./similar-row";

/**
 * A ranked list, presented as one.
 *
 * Deliberately not the events table: that is time-ordered and cursor-paged, and
 * reusing it would put a Time column above rows sorted by something else.
 *
 * Stays a Server Component. Only the rows are interactive, so only they cross
 * the boundary — the coverage line below is the one thing on this page that
 * tells a reader whether an empty result is an answer or an artefact, and it
 * has no business in the bundle.
 */
export function SimilarResults({
  projectId,
  response,
  services,
  seed,
  canTombstone,
}: {
  projectId: string;
  response: SimilarResponse;
  services: ServiceRecord[];
  seed: EventRecord | null;
  canTombstone: boolean;
}) {
  const names = new Map(services.map((s) => [s.id, s.process_name]));
  const { matches, eligible, embedded, pending, quarantined } = response;
  const complete = pending === 0 && quarantined === 0 && embedded >= eligible;

  return (
    <section className="mt-6">
      {seed ? (
        <div className="border border-flood p-3">
          <div className="flex flex-wrap items-baseline justify-between gap-x-3">
            <p className="rq-label text-[0.625rem] text-muted-foreground">
              Comparing against
            </p>
            {/* The card says what the matches are ranked against; "show me
                that record in full" is the immediate next question. */}
            <Link
              href={`/p/${projectId}/events/${encodeURIComponent(seed.id)}` as Route}
              className="rq-label text-[0.625rem] underline underline-offset-2"
            >
              Full record
            </Link>
          </div>
          <div className="mt-1.5 flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <Badge variant={STATUS_VARIANT[seed.status]}>{seed.status}</Badge>
            <span className="rq-data min-w-0 flex-1 text-sm break-words">
              <EventMessage event={seed} />
            </span>
          </div>
        </div>
      ) : null}

      {/*
        The coverage line is not decoration — it is how the reader knows whether
        an empty-looking result is an answer or an artefact.

        Every event with a message is queued for embedding in the same
        transaction that stores it, so the complete case is the ordinary one and
        is stated as such. Anything still queued, or set aside after repeated
        failures, is named rather than folded into a ratio: a pending backlog is
        a temporary lag, a quarantined event is genuinely not searchable, and
        those are different facts about the answer on screen.
      */}
      <p className="rq-label mt-4 text-[0.625rem] text-muted-foreground">
        {formatCount(matches.length)} {matches.length === 1 ? "match" : "matches"}
        {" · "}
        {complete ? (
          <>
            searched all {formatCount(eligible)}{" "}
            {eligible === 1 ? "event" : "events"} recorded since search was
            enabled
          </>
        ) : (
          <>
            searched {formatCount(embedded)} of {formatCount(eligible)}
            {pending > 0 ? ` · ${formatCount(pending)} still being embedded` : ""}
            {quarantined > 0
              ? ` · ${formatCount(quarantined)} could not be embedded`
              : ""}
          </>
        )}
      </p>

      {matches.length === 0 ? (
        <div className="mt-3">
          {/*
            Not "nothing was close enough" — the query orders by distance with a
            limit and no threshold, so the nearest events always come back. An
            empty list can only mean there is nothing embedded to rank, and
            saying otherwise would invent a cutoff that does not exist.
          */}
          <EmptyState
            title="Nothing to search yet"
            description="No events in this scope have been embedded, so there is nothing to rank against. Events become searchable shortly after they arrive."
          />
        </div>
      ) : (
        <ol className="mt-3 list-none border-t border-rule p-0">
          {matches.map((match) => (
            <SimilarRow
              key={match.id}
              match={match}
              projectId={projectId}
              // Resolved here rather than handing the Map across the boundary.
              serviceName={names.get(match.service_id)}
              canTombstone={canTombstone}
            />
          ))}
        </ol>
      )}
    </section>
  );
}
