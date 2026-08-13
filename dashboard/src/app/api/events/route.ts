import { NextResponse, type NextRequest } from "next/server";

import { apiFetch, type QueryValue } from "@/lib/api/client";
import type { EventPage } from "@/lib/api/types";

/**
 * Serves additional pages to the client table.
 *
 * A Route Handler rather than a Server Action: Next dispatches Server Actions
 * one at a time per client, so a reader clicking "load more" three times would
 * have the third request queue behind the first two. Pagination is a read, and
 * reads should not serialise.
 *
 * Server Components still call the API directly — routing their reads through
 * here would add an HTTP hop for nothing.
 */
export async function GET(request: NextRequest) {
  const params = request.nextUrl.searchParams;

  const projectId = params.get("project_id");
  if (!projectId) {
    return NextResponse.json(
      { error: "bad_request", message: "project_id is required" },
      { status: 400 },
    );
  }

  // `getAll`, not `get`, for the set filters. `get` returns the first value
  // only, so a three-status filter would hold on the first page and narrow to
  // one status on every "load more" after it.
  const query: Record<string, QueryValue> = {
    project_id: projectId,
    service_id: params.getAll("service"),
    service_id_not: params.getAll("service_not"),
    status: params.getAll("status"),
    status_not: params.getAll("status_not"),
    run_id: params.get("run") ?? undefined,
    search: params.get("q") ?? undefined,
    // `fields` is a repeated key too, and gets it wrong the same way: a
    // three-field search would hold on the first page and narrow to one field
    // on every "load more" after it.
    fields: params.getAll("fields"),
    mode: params.get("mode") ?? undefined,
    // No longer emitted by this dashboard, but forwarded so a stale client
    // still gets what it asked for.
    contains: params.get("contains") ?? undefined,
    metadata: params.get("metadata") ?? undefined,
    from: params.get("from") ?? undefined,
    to: params.get("to") ?? undefined,
    time_source: params.get("time") ?? undefined,
    cursor: params.get("cursor") ?? undefined,
    limit: params.get("limit") ?? undefined,
  };

  const result = await apiFetch<EventPage>("/events", { query });

  if (!result.ok) {
    return NextResponse.json(
      { error: result.code, message: result.message },
      { status: result.status || 500 },
    );
  }

  return NextResponse.json(result.data);
}
