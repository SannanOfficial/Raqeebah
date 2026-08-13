import Link from "next/link";
import type { Route } from "next";

import { Badge } from "@/components/ui/badge";
import { Copyable } from "@/components/data/copyable";
import { EmptyState } from "@/components/data/empty-state";
import { Timestamp } from "@/components/data/timestamp";
import { STATUS_VARIANT, firstLine, formatCount, shortId } from "@/lib/format";
import type { EventRecord, ServiceRecord, SimilarResponse } from "@/lib/api/types";

/**
 * A ranked list, presented as one.
 *
 * Deliberately not the events table: that is time-ordered and cursor-paged, and
 * reusing it would put a Time column above rows sorted by something else.
 */
export function SimilarResults({
  projectId,
  response,
  services,
  seed,
}: {
  projectId: string;
  response: SimilarResponse;
  services: ServiceRecord[];
  seed: EventRecord | null;
}) {
  const names = new Map(services.map((s) => [s.id, s.process_name]));
  const { matches, eligible, embedded, pending, quarantined } = response;
  const complete = pending === 0 && quarantined === 0 && embedded >= eligible;

  return (
    <section className="mt-6">
      {seed ? (
        <div className="border border-flood p-3">
          <p className="rq-label text-[0.625rem] text-muted-foreground">
            Comparing against
          </p>
          <div className="mt-1.5 flex flex-wrap items-baseline gap-x-3 gap-y-1">
            <Badge variant={STATUS_VARIANT[seed.status]}>{seed.status}</Badge>
            <span className="rq-data min-w-0 flex-1 text-sm break-words">
              <EventText event={seed} />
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
            <li
              key={match.id}
              className="grid gap-x-4 gap-y-1 border-b border-rule py-3 sm:grid-cols-[7rem_minmax(0,1fr)]"
            >
              <div className="rq-data flex flex-col gap-1 text-[0.6875rem] text-muted-foreground">
                {/*
                  A cosine distance, shown as the number it is. A filled bar
                  would read as a confidence, and flood is never a small-text
                  foreground besides.
                */}
                <span title="Cosine distance: 0 is identical">
                  d {match.distance.toFixed(3)}
                </span>
                <Timestamp value={match.timestamp} />
              </div>

              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge variant={STATUS_VARIANT[match.status]}>
                    {match.status}
                  </Badge>
                  <span className="rq-label text-[0.625rem] text-muted-foreground">
                    {names.get(match.service_id) ?? shortId(match.service_id)}
                  </span>
                  <Link
                    href={
                      `/p/${projectId}/events?run=${encodeURIComponent(match.run_id)}` as Route
                    }
                    className="rq-label text-[0.625rem] underline underline-offset-2"
                  >
                    run {shortId(match.run_id)}
                  </Link>
                  <Copyable value={match.id} label={shortId(match.id)} />
                </div>

                <p className="rq-data mt-1 text-sm break-words">
                  <EventText event={match} />
                </p>
              </div>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

/**
 * A null message means two different things and they must not be drawn alike:
 * a lifecycle event legitimately carries none, a tombstoned one had its content
 * destroyed. Mirrors `EventSummary` on the events table.
 *
 * A redacted event should never actually appear here — its embedding is deleted
 * with its message — but the branch stays, because drawing it as "no message"
 * if it ever did would be the more damaging failure.
 */
function EventText({ event }: { event: EventRecord }) {
  if (event.tombstoned) {
    return (
      <span className="text-danger line-through decoration-danger">
        content redacted
      </span>
    );
  }

  if (event.message === null) {
    return <span className="text-muted-foreground italic">no message</span>;
  }

  return <>{firstLine(event.message)}</>;
}
