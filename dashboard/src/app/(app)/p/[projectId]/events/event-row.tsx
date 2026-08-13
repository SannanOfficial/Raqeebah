"use client";

import Link from "next/link";
import type { Route } from "next";
import { useState } from "react";
import { ChevronRightIcon } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { TableCell, TableRow } from "@/components/ui/table";
import { Copyable } from "@/components/data/copyable";
import { Timestamp } from "@/components/data/timestamp";
import { TombstoneDialog } from "./tombstone-dialog";
import type { EventRecord, TimeSource } from "@/lib/api/types";
import { STATUS_VARIANT, firstLine, plural, shortId } from "@/lib/format";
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
          <EventSummary event={event} />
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

/**
 * The one-line form of an event's content.
 *
 * A null message means two entirely different things and they must not be
 * drawn the same way. Lifecycle events never carry a message — that is normal
 * and unremarkable. A tombstoned event had one and it was destroyed. Showing
 * "redacted" against a routine `init` would misdescribe the record, which on
 * an audit tool is the one thing that cannot happen.
 */
function EventSummary({ event }: { event: EventRecord }) {
  if (event.tombstoned) {
    return (
      <span className="rq-data text-xs text-muted-foreground line-through decoration-danger">
        content redacted
      </span>
    );
  }

  if (event.message === null) {
    return (
      <span className="text-xs text-muted-foreground italic">
        no message
      </span>
    );
  }

  return (
    <span className="rq-data block truncate text-xs">
      {firstLine(event.message)}
    </span>
  );
}

function EventDetail({
  event,
  serviceName,
  canTombstone,
  projectId,
  similarity,
}: {
  event: EventRecord;
  serviceName?: string;
  canTombstone: boolean;
  projectId: string;
  similarity: boolean;
}) {
  return (
    <div className="border-t border-rule px-4 py-3">
      {event.tombstoned ? (
        <div className="mb-3 border-l-2 border-danger bg-paper px-3 py-2">
          <p className="rq-label text-[0.625rem] text-danger">Redacted</p>
        </div>
      ) : event.message ? (
        <pre className="rq-data max-h-80 overflow-auto border border-rule bg-paper p-3 text-xs whitespace-pre-wrap">
          {event.message}
        </pre>
      ) : (
        <p className="text-xs text-muted-foreground italic">No message.</p>
      )}

      <dl className="mt-3 grid gap-x-6 gap-y-2 text-xs sm:grid-cols-2 lg:grid-cols-4">
        <Field label="Event id">
          <Copyable value={event.id} display={shortId(event.id, 18)} label="event id" />
        </Field>
        <Field label="Run">
          <Copyable value={event.run_id} label="run id" />
        </Field>
        <Field label="Service">
          <Copyable
            value={event.service_id}
            display={serviceName ?? shortId(event.service_id, 18)}
            label="service id"
          />
        </Field>
        <Field label="Sequence">
          <span className="rq-data">{event.sequence_number}</span>
        </Field>
        <Field label="Claimed by sender">
          <Timestamp value={event.timestamp} className="text-xs" />
        </Field>
        <Field label="Received by server">
          <Timestamp value={event.created_at} className="text-xs" />
        </Field>
      </dl>

      {Object.keys(event.metadata).length > 0 ? (
        <div className="mt-3">
          <p className="rq-label text-[0.625rem] text-muted-foreground">
            Metadata
          </p>
          <pre className="rq-data mt-1 overflow-auto border border-rule bg-paper p-2 text-xs">
            {JSON.stringify(event.metadata, null, 2)}
          </pre>
        </div>
      ) : null}

      {similarity && !event.tombstoned && event.message !== null ? (
        <div className="mt-3">
          <Link
            href={`/p/${projectId}/similar?like=${encodeURIComponent(event.id)}` as Route}
            className="rq-label text-[0.625rem] underline underline-offset-2"
          >
            Find similar events
          </Link>
        </div>
      ) : null}

      {canTombstone && !event.tombstoned ? (
        <div className="mt-3 border-t border-rule pt-3">
          <TombstoneDialog eventId={event.id} sequence={event.sequence_number} />
        </div>
      ) : null}
    </div>
  );
}

function Field({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="min-w-0">
      <dt className="rq-label text-[0.5625rem] text-muted-foreground">
        {label}
      </dt>
      <dd className="mt-0.5 min-w-0 truncate">{children}</dd>
    </div>
  );
}
