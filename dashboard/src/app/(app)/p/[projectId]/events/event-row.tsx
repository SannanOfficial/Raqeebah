"use client";

import { useState } from "react";
import { ChevronRightIcon } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { TableCell, TableRow } from "@/components/ui/table";
import { EventDetail, EventMessage } from "@/components/data/event-detail";
import { Timestamp } from "@/components/data/timestamp";
import type { EventRecord, TimeSource } from "@/lib/api/types";
import { STATUS_VARIANT, plural, shortId } from "@/lib/format";
import { cn } from "@/lib/utils";

export function EventRow({
  event,
  serviceName,
  timeSource,
  canTombstone,
  projectId,
  similarity,
}: {
  event: EventRecord;
  serviceName?: string;
  timeSource: TimeSource;
  canTombstone: boolean;
  projectId: string;
  /** Whether this server can do similarity search at all. */
  similarity: boolean;
}) {
  const [open, setOpen] = useState(false);

  const when = timeSource === "received" ? event.created_at : event.timestamp;
  const multiline = event.line_count > 1;
  const fieldCount = Object.keys(event.metadata).length;
  const hasMetadata = fieldCount > 0;

  return (
    <>
      <TableRow
        onClick={() => setOpen((v) => !v)}
        className={cn("cursor-pointer hover:bg-surface", open && "bg-surface")}
      >
        <TableCell className="rq-data text-xs whitespace-nowrap text-muted-foreground">
          <span className="flex items-center gap-1">
            <ChevronRightIcon
              aria-hidden
              className={cn(
                "size-3 shrink-0 transition-transform",
                open && "rotate-90",
              )}
            />
            <Timestamp value={when} />
          </span>
        </TableCell>

        <TableCell className="text-xs">
          {serviceName ?? (
            <span className="rq-data text-muted-foreground">
              {shortId(event.service_id)}
            </span>
          )}
        </TableCell>

        <TableCell className="rq-data max-w-40 truncate text-xs text-muted-foreground">
          {event.run_id}
        </TableCell>

        <TableCell className="rq-data text-right text-xs text-muted-foreground">
          {event.sequence_number}
        </TableCell>

        <TableCell>
          <Badge variant={STATUS_VARIANT[event.status]}>{event.status}</Badge>
        </TableCell>

        <TableCell className="max-w-0">
          <span className="rq-data block truncate text-xs">
            <EventMessage event={event} />
          </span>
          {multiline || hasMetadata ? (
            <span className="rq-label mt-0.5 block text-[0.5625rem] text-muted-foreground">
              {multiline ? plural(event.line_count, "line") : null}
              {multiline && hasMetadata ? " · " : null}
              {hasMetadata ? plural(fieldCount, "field") : null}
            </span>
          ) : null}
        </TableCell>
      </TableRow>

      {open ? (
        <TableRow className="bg-surface">
          <TableCell colSpan={6} className="p-0">
            <EventDetail
              event={event}
              serviceName={serviceName}
              canTombstone={canTombstone}
              projectId={projectId}
              similarity={similarity}
            />
          </TableCell>
        </TableRow>
      ) : null}
    </>
  );
}
