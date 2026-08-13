import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import type { Route } from "next";

import { Badge } from "@/components/ui/badge";
import { ErrorPanel } from "@/components/data/error-panel";
import { EventTerminal } from "@/components/data/event-terminal";
import { listServices, tryListEvents } from "@/lib/api/resources";
import { MAX_LIMIT } from "@/lib/constants";

export const metadata: Metadata = { title: "Service" };

export default async function ServiceTerminalPage({
  params,
}: PageProps<"/p/[projectId]/services/[serviceId]">) {
  const { projectId, serviceId } = await params;

  const [services, page] = await Promise.all([
    listServices(projectId),
    tryListEvents({
      project_id: projectId,
      service_id: [serviceId],
      limit: MAX_LIMIT,
    }),
  ]);

  const service = services.find((s) => s.id === serviceId);
  if (!service) notFound();

  return (
    <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-6">
      <div className="mb-4 flex flex-wrap items-end justify-between gap-3 border-b border-rule pb-4">
        <div className="min-w-0">
          <p className="rq-label text-[0.625rem] text-muted-foreground">
            Service
          </p>
          <h1 className="mt-0.5 flex items-center gap-2 truncate text-lg font-semibold tracking-tight">
            {service.process_name}
            {service.revoked ? <Badge variant="danger">revoked</Badge> : null}
          </h1>
        </div>
        <div className="flex items-center gap-4">
          <Link
            href={
              `/p/${projectId}/events?service=${encodeURIComponent(serviceId)}` as Route
            }
            className="text-xs underline decoration-rule underline-offset-4 hover:decoration-flood"
          >
            Open in the event table
          </Link>
          <Link
            href={`/p/${projectId}/integrity#${serviceId}` as Route}
            className="text-xs underline decoration-rule underline-offset-4 hover:decoration-flood"
          >
            Verify the chain
          </Link>
        </div>
      </div>

      {page.ok ? (
        <EventTerminal
          projectId={projectId}
          initial={page.data}
          query={{ service: [serviceId], limit: String(MAX_LIMIT) }}
          emptyLabel="This service has not sent anything yet."
          liveScope={{ serviceId }}
        />
      ) : (
        <ErrorPanel
          title="Could not load this service"
          code={page.code}
          message={page.message}
        />
      )}
    </main>
  );
}
