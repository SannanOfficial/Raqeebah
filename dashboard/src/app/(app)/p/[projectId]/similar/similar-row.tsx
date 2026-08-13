"use client";

import { useId, useState } from "react";
import Link from "next/link";
import type { Route } from "next";
import { ChevronRightIcon } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Copyable } from "@/components/data/copyable";
import { EventDetail, EventMessage } from "@/components/data/event-detail";
import { Timestamp } from "@/components/data/timestamp";
import type { EventRecord } from "@/lib/api/types";
import { STATUS_VARIANT, shortId } from "@/lib/format";
import { cn } from "@/lib/utils";

/**
 * One ranked match, expandable to its full record.
 *
 * Unlike the events table this does **not** make the whole row clickable. A row
 * here already contains a link to the run and a copy button, and wrapping those
 * in a click target would nest interactive elements. The expander is its own
 * button over the distance, status and message — the parts that are not already
 * something else.
 */
export function SimilarRow({
  match,
  projectId,
  serviceName,
  canTombstone,
}: {
  match: EventRecord & { distance: number };
  projectId: string;
  serviceName?: string;
  canTombstone: boolean;
}) {
  const [open, setOpen] = useState(false);
  const detailId = useId();

  return (
    <li className="border-b border-rule">
      <div className="grid gap-x-4 gap-y-1 py-3 sm:grid-cols-[7rem_minmax(0,1fr)]">
        <div className="rq-data flex flex-col gap-1 text-[0.6875rem] text-muted-foreground">
          {/*
            A cosine distance, shown as the number it is. A filled bar would
            read as a confidence, and flood is never a small-text foreground
            besides.
          */}
          <span title="Cosine distance: 0 is identical">
            d {match.distance.toFixed(3)}
          </span>
          <Timestamp value={match.timestamp} />
        </div>

        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <Badge variant={STATUS_VARIANT[match.status]}>{match.status}</Badge>
            <span className="rq-label text-[0.625rem] text-muted-foreground">
              {serviceName ?? shortId(match.service_id)}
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

          <button
            type="button"
            aria-expanded={open}
            aria-controls={detailId}
            onClick={() => setOpen((v) => !v)}
            className="mt-1 flex w-full cursor-pointer items-start gap-1 text-left"
          >
            <ChevronRightIcon
              aria-hidden
              className={cn(
                "mt-1 size-3 shrink-0 text-muted-foreground transition-transform",
                open && "rotate-90",
              )}
            />
            <span className="rq-data min-w-0 flex-1 text-sm break-words">
              <EventMessage event={match} />
            </span>
          </button>
        </div>
      </div>

      {open ? (
        <div id={detailId} className="bg-surface">
          <EventDetail
            event={match}
            serviceName={serviceName}
            canTombstone={canTombstone}
            projectId={projectId}
            // True by construction: the page returns early when the server
            // cannot search by meaning, so there are no matches without it.
            similarity
          />
        </div>
      ) : null}
    </li>
  );
}
