import { NextResponse, type NextRequest } from "next/server";

import { SESSION_COOKIE, buildUrl } from "@/lib/api/client";

/**
 * The browser's end of the live stream.
 *
 * `apiFetch` cannot carry this: it asks for JSON, aborts the body after ten
 * seconds, and buffers the whole response. So this holds its own upstream
 * connection and hands the body straight back — the hop is transport, never
 * translation, which is why it never has to parse a frame.
 *
 * The session cookie is what makes it work at all. `EventSource` cannot set a
 * header but does send same-origin cookies, and this is the one place that
 * becomes a backend credential.
 */
const STREAM_HEADERS = {
  "content-type": "text/event-stream; charset=utf-8",
  // `no-transform` is the one that matters beyond caching: a compressed
  // event stream buffers, and a buffered event stream looks dead.
  "cache-control": "no-cache, no-transform",
  "x-accel-buffering": "no",
  connection: "keep-alive",
};

function failure(status: number, error: string, message: string) {
  return NextResponse.json({ error, message }, { status });
}

export async function GET(request: NextRequest) {
  const params = request.nextUrl.searchParams;

  const projectId = params.get("project_id");
  if (!projectId) {
    return failure(400, "bad_request", "project_id is required");
  }

  const token = request.cookies.get(SESSION_COOKIE)?.value;
  if (!token) {
    return failure(401, "unauthenticated", "authentication required");
  }

  // An allowlist. Nothing else the caller invents reaches the backend.
  const url = buildUrl("/live", {
    project_id: projectId,
    service_id: params.get("service_id") ?? undefined,
    run_id: params.get("run_id") ?? undefined,
  });

  let upstream: Response;
  try {
    upstream = await fetch(url, {
      headers: {
        accept: "text/event-stream",
        cookie: `${SESSION_COOKIE}=${token}`,
      },
      cache: "no-store",
      redirect: "error",
      // The whole teardown chain hangs off this. A closed tab aborts the
      // request, which aborts this fetch, which closes the socket to the
      // backend, which drops its subscription and its seat. Without it every
      // abandoned tab leaves one behind for good.
      signal: request.signal,
    });
  } catch {
    return failure(502, "transport_error", "Could not reach the Raqeebah server.");
  }

  if (!upstream.ok || !upstream.body) {
    // Forwarded with its real status, and deliberately not as a stream. A
    // non-200 makes EventSource fail the connection for good rather than
    // reconnect, which is what stops a refused client hammering.
    const body = await upstream.text().catch(() => "");
    return new Response(body || "{}", {
      status: upstream.status,
      headers: { "content-type": "application/json" },
    });
  }

  return new Response(upstream.body, { status: 200, headers: STREAM_HEADERS });
}
