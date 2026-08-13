import type { Metadata } from "next";

import { EmptyState } from "@/components/data/empty-state";
import { ErrorPanel } from "@/components/data/error-panel";
import { EventTerminal } from "@/components/data/event-terminal";
import { ComparePicker, type PanelOption } from "./compare-picker";
import { listServices, tryListEvents, tryListRuns } from "@/lib/api/resources";
import { many, rangeToFrom } from "@/lib/query/filters";
import {
  MAX_PANELS,
  PANEL_LIMIT,
  decodeRunKey,
  encodeRunKey,
} from "@/lib/query/compare";

export const metadata: Metadata = { title: "Compare" };

export default async function ComparePage({
  params,
  searchParams,
}: PageProps<"/p/[projectId]/compare">) {
  const { projectId } = await params;
  const query = await searchParams;

  // `many`, not `parseSetFilter` — there is no sense in which you would ask
  // to compare everything *except* two runs.
  const selectedRuns = many(query.run);
  const selectedServices = many(query.service);

  const [services, runPage] = await Promise.all([
    listServices(projectId),
    tryListRuns({
      project_id: projectId,
      from: rangeToFrom("30d"),
      limit: 200,
    }),
  ]);

  const serviceNames = new Map(services.map((s) => [s.id, s.process_name]));

  const runOptions: PanelOption[] = (runPage.ok ? runPage.data.runs : []).map(
    (run) => ({
      value: encodeRunKey(run.service_id, run.run_id),
      label: run.run_id,
      hint: serviceNames.get(run.service_id),
    }),
  );

  const serviceOptions: PanelOption[] = services.map((service) => ({
    value: service.id,
    label: service.process_name,
    hint: service.revoked ? "revoked" : undefined,
  }));

  const panels = [
    ...selectedRuns.map((key) => ({ kind: "run" as const, key })),
    ...selectedServices.map((key) => ({ kind: "service" as const, key })),
  ].slice(0, MAX_PANELS);

  const loaded = await Promise.all(
    panels.map(async (panel) => {
      if (panel.kind === "run") {
        const run = decodeRunKey(panel.key);
        if (!run) return null;
        return {
          id: panel.key,
          title: run.runId,
          subtitle: serviceNames.get(run.serviceId) ?? "unknown service",
          liveScope: { runId: run.runId, serviceId: run.serviceId },
          terminalQuery: {
            run: run.runId,
            service: [run.serviceId],
            limit: String(PANEL_LIMIT),
          },
          page: await tryListEvents({
            project_id: projectId,
            run_id: run.runId,
            service_id: [run.serviceId],
            limit: PANEL_LIMIT,
          }),
        };
      }

      return {
        id: panel.key,
        title: serviceNames.get(panel.key) ?? "unknown service",
        subtitle: "every run",
        liveScope: { serviceId: panel.key },
        terminalQuery: {
          service: [panel.key],
          limit: String(PANEL_LIMIT),
        },
        page: await tryListEvents({
          project_id: projectId,
          service_id: [panel.key],
          limit: PANEL_LIMIT,
        }),
      };
    }),
  );

  const ready = loaded.filter((panel) => panel !== null);

  return (
    <main className="flex min-h-0 flex-1 flex-col px-4 py-5">
      <div className="mb-4">
        <h1 className="text-lg font-semibold tracking-tight">Compare</h1>
        <p className="mt-0.5 text-sm text-muted-foreground">
          Runs and services read side by side. Each panel is live and scrolls on
          its own.
        </p>
      </div>

      <ComparePicker
        runs={runOptions}
        services={serviceOptions}
        selectedRuns={selectedRuns}
        selectedServices={selectedServices}
      />

      {ready.length === 0 ? (
        <EmptyState
          className="mt-6"
          title="Nothing to compare yet"
          description="Pick two or more runs or services above. The choice is in the address, so a comparison can be sent to someone else."
        />
      ) : (
        // One row that scrolls sideways rather than a grid that reflows: the
        // panels have to stay a readable width, and a stack trace is what
        // decides that width.
        <div className="mt-4 flex gap-3 overflow-x-auto pb-2">
          {ready.map((panel) => (
            <section
              key={panel.id}
              className="flex h-[70vh] w-[34rem] shrink-0 flex-col"
            >
              <div className="mb-1 min-w-0 border-b border-rule pb-1">
                <h2 className="rq-data truncate text-sm">{panel.title}</h2>
                <p className="rq-label text-[0.625rem] text-muted-foreground">
                  {panel.subtitle}
                </p>
              </div>

              {panel.page.ok ? (
                <EventTerminal
                  key={panel.id}
                  fill
                  projectId={projectId}
                  initial={panel.page.data}
                  query={panel.terminalQuery}
                  liveScope={panel.liveScope}
                  emptyLabel="Nothing recorded here."
                />
              ) : (
                <ErrorPanel
                  title="Could not load this panel"
                  code={panel.page.code}
                  message={panel.page.message}
                />
              )}
            </section>
          ))}
        </div>
      )}
    </main>
  );
}
