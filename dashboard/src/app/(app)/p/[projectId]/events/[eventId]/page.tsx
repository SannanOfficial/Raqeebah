import type { Metadata } from "next";
import Link from "next/link";
import type { Route } from "next";

import { Badge } from "@/components/ui/badge";
import { EventDetail } from "@/components/data/event-detail";
import { getCapabilities, getEvent, listServices } from "@/lib/api/resources";
import { currentUser, can } from "@/lib/session";
import { STATUS_VARIANT } from "@/lib/format";

// Static rather than generated: a `generateMetadata` carrying the id would cost
// a second fetch of the same record for a browser-tab string.
export const metadata: Metadata = { title: "Event" };

export default async function EventPage({
  params,
}: PageProps<"/p/[projectId]/events/[eventId]">) {
  const { projectId, eventId } = await params;

  // `getEvent` goes through `apiRequire`, so a missing event and one belonging
  // to another project both render the not-found page — the server declines to
  // distinguish them, and so does this.
  const [event, services, user, capabilities] = await Promise.all([
    getEvent(projectId, eventId),
    listServices(projectId),
    currentUser(),
    getCapabilities(),
  ]);

  const serviceName = services.find((s) => s.id === event.service_id)
    ?.process_name;

  return (
    <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-6">
      <div className="mb-4 border-b border-rule pb-4">
        <Link
          href={`/p/${projectId}/events` as Route}
          className="rq-label text-[0.625rem] underline underline-offset-2"
        >
          Events
        </Link>
        <div className="mt-1.5 flex flex-wrap items-center gap-3">
          <h1 className="rq-data min-w-0 truncate text-lg">{event.id}</h1>
          <Badge variant={STATUS_VARIANT[event.status]}>{event.status}</Badge>
        </div>
      </div>

      <EventDetail
        variant="page"
        event={event}
        serviceName={serviceName}
        canTombstone={can.tombstoneEvent(user.role)}
        projectId={projectId}
        similarity={capabilities.ok && capabilities.data.vector}
      />

      <div className="mt-6 flex flex-wrap gap-x-5 gap-y-2 border-t border-rule pt-4 text-xs">
        <Link
          href={
            `/p/${projectId}/runs/${encodeURIComponent(event.run_id)}` as Route
          }
          className="underline decoration-rule underline-offset-4 hover:decoration-flood"
        >
          Open the run
        </Link>
        <Link
          href={
            `/p/${projectId}/events?run=${encodeURIComponent(event.run_id)}` as Route
          }
          className="underline decoration-rule underline-offset-4 hover:decoration-flood"
        >
          Open in the event table
        </Link>
      </div>
    </main>
  );
}
