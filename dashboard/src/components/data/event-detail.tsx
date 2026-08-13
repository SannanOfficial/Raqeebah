import Link from "next/link";
import type { Route } from "next";

import { Copyable } from "@/components/data/copyable";
import { Timestamp } from "@/components/data/timestamp";
import { TombstoneDialog } from "@/components/data/tombstone-dialog";
import type { EventRecord } from "@/lib/api/types";
import { firstLine, shortId } from "@/lib/format";
import { cn } from "@/lib/utils";

/**
 * The full record of one event, wherever it is being shown.
 *
 * **This file deliberately carries no `"use client"`.** It holds no state of its
 * own, and every interactive part it renders — `Copyable`, `Timestamp`,
 * `TombstoneDialog` — carries its own directive. That is what lets the permalink
 * page render this on the server while an expanded table row renders it on the
 * client. Adding a `useState` here would silently drag the permalink page across
 * the boundary, and nothing would say so.
 */
export function EventDetail({
  event,
  serviceName,
  canTombstone,
  projectId,
  similarity,
  variant = "inline",
}: {
  event: EventRecord;
  serviceName?: string;
  canTombstone: boolean;
  projectId: string;
  /** Whether this server can do similarity search at all. */
  similarity: boolean;
  /**
   * `inline` sits inside a row and is bounded; `page` is the record on its own.
   * This controls spacing and the message height cap only — never what the
   * record claims, which would defeat the point of a shareable link.
   */
  variant?: "inline" | "page";
}) {
  const inline = variant === "inline";

  return (
    <div className={cn(inline && "border-t border-rule px-4 py-3")}>
      {event.tombstoned ? (
        <div className="mb-3 border-l-2 border-danger bg-paper px-3 py-2">
          <p className="rq-label text-[0.625rem] text-danger">Redacted</p>
        </div>
      ) : event.message ? (
        <pre
          className={cn(
            "rq-data overflow-auto border border-rule bg-paper p-3 text-xs whitespace-pre-wrap",
            inline && "max-h-80",
          )}
        >
          {event.message}
        </pre>
      ) : (
        <p className="text-xs text-muted-foreground italic">No message.</p>
      )}

      <dl className="mt-3 grid gap-x-6 gap-y-2 text-xs sm:grid-cols-2 lg:grid-cols-4">
        <Field label="Event id">
          <Copyable
            value={event.id}
            display={shortId(event.id, 18)}
            label="event id"
          />
        </Field>
        <Field label="Run">
          {/* The run is a place, not just a value — every view of an event
              raises the question of what else that execution did. */}
          <Link
            href={`/p/${projectId}/runs/${encodeURIComponent(event.run_id)}` as Route}
            className="rq-data underline decoration-rule underline-offset-4 hover:decoration-flood"
          >
            {shortId(event.run_id, 18)}
          </Link>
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

      <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2">
        {/* Suppressed on the permalink page, where it would point at itself. */}
        {inline ? (
          <Link
            href={`/p/${projectId}/events/${encodeURIComponent(event.id)}` as Route}
            className="rq-label text-[0.625rem] underline underline-offset-2"
          >
            Full record
          </Link>
        ) : null}

        {similarity && !event.tombstoned && event.message !== null ? (
          <Link
            href={
              `/p/${projectId}/similar?like=${encodeURIComponent(event.id)}` as Route
            }
            className="rq-label text-[0.625rem] underline underline-offset-2"
          >
            Find similar events
          </Link>
        ) : null}
      </div>

      {canTombstone && !event.tombstoned ? (
        <div className="mt-3 border-t border-rule pt-3">
          <TombstoneDialog
            eventId={event.id}
            sequence={event.sequence_number}
          />
        </div>
      ) : null}
    </div>
  );
}

/**
 * The one-line form of an event's content.
 *
 * A null message means two entirely different things and they must not be drawn
 * the same way. Lifecycle events never carry a message — that is normal and
 * unremarkable. A tombstoned event had one and it was destroyed. Showing
 * "redacted" against a routine `init` would misdescribe the record, which on an
 * audit tool is the one thing that cannot happen.
 *
 * Renders no wrapper of its own, so each caller keeps its own truncation and
 * sizing. The terminal (`event-terminal.tsx`) deliberately does *not* use this:
 * it draws into the fixed `--rq-term-*` palette that never inverts, and pulling
 * that in here would mean either parameterising the palette or restyling the
 * terminal.
 */
export function EventMessage({
  event,
  className,
}: {
  event: EventRecord;
  className?: string;
}) {
  if (event.tombstoned) {
    return (
      <span className={cn("text-danger line-through decoration-danger", className)}>
        content redacted
      </span>
    );
  }

  if (event.message === null) {
    return (
      <span className={cn("text-muted-foreground italic", className)}>
        no message
      </span>
    );
  }

  return <>{firstLine(event.message)}</>;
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
