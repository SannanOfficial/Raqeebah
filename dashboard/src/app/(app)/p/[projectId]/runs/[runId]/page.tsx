import type { Metadata } from "next";
import Link from "next/link";
import type { Route } from "next";

import { ErrorPanel } from "@/components/data/error-panel";
import { EventTerminal } from "@/components/data/event-terminal";
import { tryListEvents } from "@/lib/api/resources";
import { MAX_LIMIT } from "@/lib/constants";

export const metadata: Metadata = { title: "Run" };

export default async function RunTerminalPage({
  params,
}: PageProps<"/p/[projectId]/runs/[runId]">) {
  const { projectId, runId } = await params;

  const page = await tryListEvents({
    project_id: projectId,
    run_id: runId,
    limit: MAX_LIMIT,
  });

  return (
    <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-6">
      <div className="mb-4 flex flex-wrap items-end justify-between gap-3 border-b border-rule pb-4">
        <div className="min-w-0">
          <p className="rq-label text-[0.625rem] text-muted-foreground">Run</p>
          <h1 className="rq-data mt-0.5 truncate text-lg">{runId}</h1>
        </div>
        <Link
          href={
            `/p/${projectId}/events?run=${encodeURIComponent(runId)}` as Route
          }
          className="text-xs underline decoration-rule underline-offset-4 hover:decoration-flood"
        >
          Open in the event table
        </Link>
      </div>

      {page.ok ? (
        <EventTerminal
          projectId={projectId}
          initial={page.data}
          query={{ run: runId, limit: String(MAX_LIMIT) }}
          emptyLabel="No events under this run id."
          liveScope={{ runId }}
        />
      ) : (
        <ErrorPanel
          title="Could not load this run"
          code={page.code}
          message={page.message}
        />
      )}
    </main>
  );
}
