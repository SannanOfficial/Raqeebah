import type { Metadata } from "next";

import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/data/empty-state";
import { ErrorPanel } from "@/components/data/error-panel";
import { FindingsList } from "@/components/data/findings";
import { listServices, verifyService } from "@/lib/api/resources";
import { plural } from "@/lib/format";

export const metadata: Metadata = { title: "Integrity" };

export default async function IntegrityPage({
  params,
}: PageProps<"/p/[projectId]/integrity">) {
  const { projectId } = await params;
  const services = await listServices(projectId);

  // Verification walks every event in a chain, so the services are checked
  // concurrently rather than one after another.
  const reports = await Promise.all(
    services.map(async (service) => ({
      service,
      report: await verifyService(service.id),
    })),
  );

  const broken = reports.filter((r) => r.report.ok && !r.report.data.verified);

  return (
    <main className="mx-auto w-full max-w-4xl flex-1 px-4 py-6">
      <div className="border-b border-rule pb-4">
        <h1 className="text-lg font-semibold tracking-tight">Integrity</h1>
        <p className="mt-0.5 max-w-2xl text-sm text-muted-foreground">
          Each service&rsquo;s chain is recomputed from its events and checked
          against every stored signature and the local checkpoint. This proves
          nothing was altered or removed after it was written — it does not
          prove the events were true when they were sent.
        </p>
      </div>

      {broken.length > 0 ? (
        <p
          role="alert"
          className="mt-4 border-l-2 border-danger bg-surface px-4 py-2.5 text-sm text-danger"
        >
          {broken.length} of {services.length}{" "}
          {services.length === 1 ? "chain" : "chains"} did not verify.
        </p>
      ) : null}

      {services.length === 0 ? (
        <EmptyState
          className="mt-6"
          title="Nothing to verify"
          description="This project has no services yet."
        />
      ) : (
        <div className="mt-6 space-y-8">
          {reports.map(({ service, report }) => (
            <section key={service.id}>
              <div className="flex flex-wrap items-center gap-2 border-b border-rule pb-2">
                <h2 className="text-sm font-medium">{service.process_name}</h2>
                {service.revoked ? (
                  <Badge variant="neutral">revoked</Badge>
                ) : null}
                {report.ok ? (
                  // An empty chain is neither verified nor failed. Badging it
                  // "verified" would be an assurance about nothing.
                  <Badge
                    variant={
                      report.data.events_checked === 0
                        ? "neutral"
                        : report.data.verified
                          ? "success"
                          : "danger"
                    }
                    className="ml-auto"
                  >
                    {report.data.events_checked === 0
                      ? "empty"
                      : report.data.verified
                        ? "verified"
                        : "failed"}
                  </Badge>
                ) : null}
              </div>

              <div className="mt-3">
                {report.ok ? (
                  <FindingsList
                    findings={report.data.findings}
                    verified={report.data.verified}
                    recordsChecked={report.data.events_checked}
                    checkedLabel={`${plural(report.data.events_checked, "event")} and ${plural(report.data.signatures_checked, "signature")} checked.`}
                  />
                ) : (
                  <ErrorPanel
                    title="Could not verify this chain"
                    code={report.code}
                    message={report.message}
                  />
                )}
              </div>
            </section>
          ))}
        </div>
      )}
    </main>
  );
}
