import type { Metadata } from "next";
import Link from "next/link";
import type { Route } from "next";

import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/data/empty-state";
import { ErrorPanel } from "@/components/data/error-panel";
import { ReceiptLagPanel } from "@/components/data/receipt-lag";
import { Timestamp } from "@/components/data/timestamp";
import { VolumeChart } from "@/components/data/volume-chart";
import {
  getAnalytics,
  getProject,
  listServices,
  tryListRuns,
} from "@/lib/api/resources";
import { OUTCOME_LABEL, OUTCOME_VARIANT, formatCount } from "@/lib/format";
import { windowStart } from "@/lib/query/filters";

export const metadata: Metadata = { title: "Overview" };

export default async function ProjectOverview({
  params,
}: PageProps<"/p/[projectId]">) {
  const { projectId } = await params;
  const since = windowStart(24 * 7);

  const [project, services, analytics, receipts, failing] = await Promise.all([
    getProject(projectId),
    listServices(projectId),
    getAnalytics({ project_id: projectId, from: since }),
    // A second read rather than one shared with the chart: the two answer
    // different questions and cannot share an axis. Volume belongs on the
    // sender's timeline, lag on the server's.
    getAnalytics({
      project_id: projectId,
      from: since,
      bucket_source: "received",
    }),
    tryListRuns({
      project_id: projectId,
      outcome: ["failed"],
      from: since,
      limit: 8,
    }),
  ]);

  const serviceNames = new Map(services.map((s) => [s.id, s.process_name]));
  const revoked = services.filter((s) => s.revoked);

  return (
    <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-6">
      <div className="border-b border-rule pb-4">
        <h1 className="text-lg font-semibold tracking-tight">{project.name}</h1>
        <p className="mt-0.5 text-sm text-muted-foreground">
          The last seven days.
        </p>
      </div>

      <section className="mt-6">
        <h2 className="rq-label text-[0.625rem] text-muted-foreground">
          Volume
        </h2>
        {analytics.ok ? (
          <VolumeChart buckets={analytics.data.buckets} className="mt-3" />
        ) : (
          <ErrorPanel
            className="mt-3"
            title="Could not load volume"
            code={analytics.code}
            message={analytics.message}
          />
        )}
      </section>

      <section className="mt-8">
        <h2 className="rq-label text-[0.625rem] text-muted-foreground">
          Receipt lag
        </h2>
        {receipts.ok ? (
          <ReceiptLagPanel
            className="mt-3"
            lag={receipts.data.lag}
            services={receipts.data.service_lag}
          />
        ) : (
          <ErrorPanel
            className="mt-3"
            title="Could not load receipt lag"
            code={receipts.code}
            message={receipts.message}
          />
        )}
      </section>

      <div className="mt-8 grid gap-8 lg:grid-cols-2">
        <section>
          <div className="flex items-baseline justify-between gap-3 border-b border-rule pb-2">
            <h2 className="rq-label text-[0.625rem] text-muted-foreground">
              Recent failures
            </h2>
            <Link
              href={`/p/${projectId}/runs?outcome=failed` as Route}
              className="text-xs underline decoration-rule underline-offset-4 hover:decoration-flood"
            >
              All failed runs
            </Link>
          </div>

          {!failing.ok ? (
            <ErrorPanel
              className="mt-3"
              title="Could not load runs"
              code={failing.code}
              message={failing.message}
            />
          ) : failing.data.runs.length === 0 ? (
            <p className="mt-3 text-sm text-muted-foreground">
              No failed runs in this window.
            </p>
          ) : (
            <ul>
              {failing.data.runs.map((run) => (
                <li key={`${run.service_id}-${run.run_id}`}>
                  <Link
                    href={
                      `/p/${projectId}/events?run=${encodeURIComponent(run.run_id)}` as Route
                    }
                    className="flex items-center gap-3 border-b border-rule py-2.5 transition-colors hover:bg-surface"
                  >
                    <Badge variant={OUTCOME_VARIANT[run.outcome]}>
                      {OUTCOME_LABEL[run.outcome]}
                    </Badge>
                    <span className="rq-data min-w-0 flex-1 truncate text-xs">
                      {run.run_id}
                    </span>
                    <span className="shrink-0 text-xs text-muted-foreground">
                      {serviceNames.get(run.service_id) ?? "unknown service"}
                    </span>
                    <Timestamp
                      value={run.last_event_at}
                      relative
                      className="shrink-0 text-xs text-muted-foreground"
                    />
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section>
          <div className="flex items-baseline justify-between gap-3 border-b border-rule pb-2">
            <h2 className="rq-label text-[0.625rem] text-muted-foreground">
              Services
            </h2>
            <Link
              href={`/p/${projectId}/services` as Route}
              className="text-xs underline decoration-rule underline-offset-4 hover:decoration-flood"
            >
              Manage
            </Link>
          </div>

          {services.length === 0 ? (
            <EmptyState
              className="mt-3"
              title="No services"
              description="Register one to start sending events."
            />
          ) : (
            <>
              <ul>
                {services.map((service) => (
                  <li
                    key={service.id}
                    className="flex items-center gap-3 border-b border-rule py-2.5"
                  >
                    <span className="min-w-0 flex-1 truncate text-sm">
                      {service.process_name}
                    </span>
                    {service.revoked ? (
                      <Badge variant="danger">revoked</Badge>
                    ) : null}
                    <Timestamp
                      value={service.created_at}
                      relative
                      className="shrink-0 text-xs text-muted-foreground"
                    />
                  </li>
                ))}
              </ul>
              <p className="mt-2 text-xs text-muted-foreground">
                {formatCount(services.length)}{" "}
                {services.length === 1 ? "service" : "services"}
                {revoked.length > 0
                  ? `, ${formatCount(revoked.length)} revoked`
                  : ""}
              </p>
            </>
          )}
        </section>
      </div>
    </main>
  );
}
