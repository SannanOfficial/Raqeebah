import type { Metadata } from "next";

import { Badge } from "@/components/ui/badge";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { EmptyState } from "@/components/data/empty-state";
import { ErrorPanel } from "@/components/data/error-panel";
import { FindingsList } from "@/components/data/findings";
import { Timestamp } from "@/components/data/timestamp";
import { AuditFiltersBar } from "./audit-filters";
import { listAudit, listUsers, verifyAudit } from "@/lib/api/resources";
import {
  encodeSetFilter,
  parseAuditFilters,
  rangeToFrom,
} from "@/lib/query/filters";
import { formatCount, plural, shortId } from "@/lib/format";

export const metadata: Metadata = { title: "Audit log" };

/** Actions that destroy or grant something get the eye; the rest are routine. */
const NOTABLE = new Set([
  "tombstone_event",
  "revoke_service",
  "delete_user",
  "update_role",
  "reset_superadmin",
  "revoke_sessions",
  "revoke_membership",
  "repair_audit_actors",
]);

export default async function AuditPage({
  searchParams,
}: PageProps<"/admin/audit">) {
  const filters = parseAuditFilters(await searchParams);

  const [verification, page, users] = await Promise.all([
    verifyAudit(),
    listAudit({
      ...encodeSetFilter("action", filters.action),
      ...encodeSetFilter("actor_email", filters.actor),
      from: rangeToFrom(filters.range),
      limit: filters.limit,
    }),
    listUsers(),
  ]);

  return (
    <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-6">
      <div className="border-b border-rule pb-4">
        <h1 className="text-lg font-semibold tracking-tight">Audit log</h1>
        <p className="mt-0.5 max-w-2xl text-sm text-muted-foreground">
          Every administrative action.
        </p>
      </div>

      <section className="mt-5">
        <h2 className="rq-label mb-2 text-[0.625rem] text-muted-foreground">
          Chain status
        </h2>
        {verification.ok ? (
          <FindingsList
            findings={verification.data.findings}
            verified={verification.data.verified}
            recordsChecked={verification.data.entries_checked}
            checkedLabel={`${plural(verification.data.entries_checked, "entry", "entries")} and ${plural(verification.data.signatures_checked, "signature")} checked.`}
          />
        ) : (
          <ErrorPanel
            title="Could not verify the audit chain"
            code={verification.code}
            message={verification.message}
          />
        )}
      </section>

      <section className="mt-8">
        <h2 className="rq-label mb-2 text-[0.625rem] text-muted-foreground">
          Entries
        </h2>

        <AuditFiltersBar
          filters={filters}
          users={users.ok ? users.data : []}
        />

        {!page.ok ? (
          <ErrorPanel
            className="mt-4"
            title="Could not load the audit log"
            code={page.code}
            message={page.message}
          />
        ) : page.data.entries.length === 0 ? (
          <EmptyState
            className="mt-4"
            title="No entries"
            description="Nothing matched this filter."
          />
        ) : (
          <div className="mt-4 overflow-x-auto border border-rule">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="w-16 text-right">Seq</TableHead>
                  <TableHead className="w-44">When</TableHead>
                  <TableHead className="w-48">Actor</TableHead>
                  <TableHead className="w-44">Action</TableHead>
                  <TableHead>Target</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {page.data.entries.map((entry) => (
                  <TableRow key={entry.sequence_number} className="hover:bg-surface">
                    <TableCell className="rq-data text-right text-xs text-muted-foreground">
                      {entry.sequence_number}
                    </TableCell>

                    <TableCell className="text-xs text-muted-foreground">
                      <Timestamp value={entry.timestamp} />
                    </TableCell>

                    <TableCell className="text-xs">
                      {entry.actor_email ?? (
                        <span className="text-muted-foreground italic">
                          host CLI
                        </span>
                      )}
                    </TableCell>

                    <TableCell>
                      <Badge
                        variant={
                          NOTABLE.has(entry.action) ? "danger" : "neutral"
                        }
                      >
                        {entry.action.replace(/_/g, " ")}
                      </Badge>
                    </TableCell>

                    <TableCell className="max-w-0">
                      <span className="rq-data block truncate text-xs text-muted-foreground">
                        {shortId(entry.target_id, 18)}
                      </span>
                      {Object.keys(entry.details).length > 0 ? (
                        <span className="rq-data block truncate text-[0.6875rem] text-muted-foreground">
                          {JSON.stringify(entry.details)}
                        </span>
                      ) : null}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        )}

        {page.ok && page.data.entries.length > 0 ? (
          <p className="mt-3 text-xs text-muted-foreground">
            {formatCount(page.data.entries.length)} shown
            {page.data.next_cursor
              ? " · older entries exist in this range"
              : " · nothing older in this range"}
          </p>
        ) : null}
      </section>
    </main>
  );
}
