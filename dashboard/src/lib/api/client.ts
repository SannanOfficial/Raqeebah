import "server-only";

import { cookies } from "next/headers";
import { notFound, redirect } from "next/navigation";

export const SESSION_COOKIE = "raqeebah_session";

export const BASE_URL = process.env.RQ_API_URL ?? "http://127.0.0.1:3000";
const DEFAULT_TIMEOUT_MS = 10_000;

/**
 * Stable machine-readable failure codes.
 *
 * The first group is what the server's own error type emits. The last three
 * are synthesised here: the server never sends them, but a client that only
 * models the server's vocabulary has nowhere to put a DNS failure or a
 * plain-text rejection.
 */
export type ApiErrorCode =
  | "invalid_api_key"
  | "bad_signature"
  | "stale_timestamp"
  | "unauthenticated"
  | "service_revoked"
  | "forbidden"
  | "not_found"
  | "bad_request"
  | "rate_limited"
  | "feature_unavailable"
  | "internal_error"
  | "transport_error"
  | "unparseable_response";

export interface ApiFailure {
  ok: false;
  status: number;
  code: ApiErrorCode;
  message: string;
}

export type ApiResult<T> = { ok: true; status: number; data: T } | ApiFailure;

export type QueryValue =
  | string
  | number
  | boolean
  | null
  | undefined
  | readonly string[];

export interface ApiRequest {
  method?: "GET" | "POST" | "PUT" | "DELETE";
  query?: Record<string, QueryValue>;
  /**
   * Serialised as JSON. Pass `{}` rather than omitting it for endpoints whose
   * only fields are optional — `POST /services/{id}/revoke` still requires a
   * body, and omitting it yields a plain-text 400 that reads like a server
   * bug.
   */
  body?: unknown;
  /** `none` skips cookie forwarding — only login and logout need that. */
  auth?: "session" | "none";
  timeoutMs?: number;
}

export class ApiClientError extends Error {
  constructor(readonly failure: ApiFailure) {
    super(`${failure.code}: ${failure.message}`);
    this.name = "ApiClientError";
  }
}

export function buildUrl(path: string, query: ApiRequest["query"]): string {
  const url = new URL(path, BASE_URL);
  if (query) {
    for (const [key, value] of Object.entries(query)) {
      // Absent filters must not become `&status=`, which the server would
      // reject as an invalid status rather than treat as unset.
      if (value === undefined || value === null || value === "") continue;

      // `append`, not `set` — a multi-valued filter is repeated keys, and
      // `set` would keep only the last, silently narrowing the query.
      if (Array.isArray(value)) {
        for (const item of value) {
          if (item !== "") url.searchParams.append(key, item);
        }
        continue;
      }

      url.searchParams.append(key, String(value));
    }
  }
  return url.toString();
}

function statusToCode(status: number): ApiErrorCode {
  if (status === 401) return "unauthenticated";
  if (status === 403) return "forbidden";
  if (status === 404) return "not_found";
  if (status === 429) return "rate_limited";
  if (status === 501) return "feature_unavailable";
  // 415 and 422 only ever come from an extractor rejection, and neither
  // appears in the server's error enum — so they have no code to map from.
  if (status === 400 || status === 415 || status === 422) return "bad_request";
  return "internal_error";
}

/**
 * Reads an error body that may be either of two shapes.
 *
 * Handlers return `{ error, message }` as JSON. But axum's *extractors* reject
 * before any handler runs — a missing required query parameter, malformed
 * JSON, a missing content type — and those return plain text. Parsing blindly
 * as JSON throws on exactly the requests a buggy client produces, turning a
 * clear 400 into an unhandled exception.
 */
async function readError(response: Response): Promise<ApiFailure> {
  const contentType = response.headers.get("content-type") ?? "";

  if (contentType.includes("application/json")) {
    const body = await response.json().catch(() => null);
    if (body && typeof body === "object" && "error" in body) {
      const parsed = body as { error: string; message?: string };
      return {
        ok: false,
        status: response.status,
        code: parsed.error as ApiErrorCode,
        message: String(parsed.message ?? parsed.error),
      };
    }
  }

  const text = await response.text().catch(() => "");
  return {
    ok: false,
    status: response.status,
    // Truncated: this is upstream text of unknown length and it ends up on a
    // page.
    message: text.trim().slice(0, 500) || response.statusText || "Request failed",
    code: statusToCode(response.status),
  };
}

/**
 * Calls the Raqeebah server. Never throws on an HTTP status — the result is a
 * discriminated union the caller must narrow.
 */
export async function apiFetch<T>(
  path: string,
  request: ApiRequest = {},
): Promise<ApiResult<T>> {
  const {
    method = "GET",
    query,
    body,
    auth = "session",
    timeoutMs = DEFAULT_TIMEOUT_MS,
  } = request;

  const headers: Record<string, string> = { accept: "application/json" };

  if (auth === "session") {
    const jar = await cookies();
    const token = jar.get(SESSION_COOKIE)?.value;
    // Exactly one cookie, by name. `jar.toString()` would ship the theme
    // preference and anything else the browser holds to the backend.
    if (token) headers.cookie = `${SESSION_COOKIE}=${token}`;
  }

  if (body !== undefined) headers["content-type"] = "application/json";

  let response: Response;
  try {
    response = await fetch(buildUrl(path, query), {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      // Audit data. A cached verification result is worse than none, and this
      // stays correct even if a route or a config later changes the default.
      cache: "no-store",
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch (error) {
    const message =
      error instanceof Error && error.name === "TimeoutError"
        ? `The server did not respond within ${timeoutMs / 1000}s.`
        : "Could not reach the Raqeebah server.";
    return { ok: false, status: 0, code: "transport_error", message };
  }

  if (!response.ok) return await readError(response);

  if (response.status === 204) {
    return { ok: true, status: response.status, data: undefined as T };
  }

  try {
    return { ok: true, status: response.status, data: (await response.json()) as T };
  } catch {
    return {
      ok: false,
      status: response.status,
      code: "unparseable_response",
      message: "The server returned a response that could not be read as JSON.",
    };
  }
}

/**
 * Like `apiFetch`, but resolves failures into Next control flow.
 *
 * This is the real authentication gate. Auth cannot be checked in a layout —
 * under partial rendering a layout does not re-run on navigation, so the
 * session would go unchecked across route changes, and a layout cannot stop
 * the rest of the route rendering anyway. Routing every read through here
 * means the check cannot be forgotten by omission.
 *
 * Note 404 covers two cases the server deliberately makes indistinguishable:
 * the thing does not exist, or it does and you may not see it. Surfacing them
 * differently would leak the shape of the deployment to a viewer.
 */
export async function apiRequire<T>(
  path: string,
  request: ApiRequest = {},
): Promise<T> {
  const result = await apiFetch<T>(path, request);
  if (result.ok) return result.data;

  if (result.code === "unauthenticated") {
    await clearSession();
    redirect("/login");
  }

  if (result.code === "not_found") notFound();

  throw new ApiClientError(result);
}

/**
 * Drops the session cookie.
 *
 * Only callable from a Server Action or Route Handler — a Server Component
 * cannot set cookies, because HTTP does not allow it once streaming has
 * started.
 */
export async function clearSession(): Promise<void> {
  try {
    const jar = await cookies();
    jar.delete(SESSION_COOKIE);
  } catch {
    // Reached from a Server Component render, where deleting is not allowed.
    // The redirect still lands the reader on /login, and the next mutation
    // clears the cookie properly.
  }
}
