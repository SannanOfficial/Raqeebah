import { RaqeebahError, ServerError } from "./error.ts";
import {
  HEADER_SERVICE_ID,
  HEADER_SIGNATURE,
  HEADER_TIMESTAMP,
  sign,
} from "./signing.ts";

/**
 * Bounds the gap between signing a request and the server reading its timestamp
 * header. The server accepts 60 seconds of lag, so a request that took longer
 * than this would start failing as `stale_timestamp` rather than as the timeout
 * it actually is.
 *
 * Rust sets a connect timeout of 5s separately; `fetch` offers only a total, so
 * this is the whole budget. The property that matters — comfortably inside the
 * signature window — is unchanged.
 */
const TOTAL_TIMEOUT_MS = 30_000;

export interface Credential {
  serviceId: string;
  hmacKey: string;
}

export class Transport {
  private readonly baseUrl: string;

  constructor(baseUrl: string) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
  }

  /**
   * Sends a signed request and returns the parsed response.
   *
   * The body is signed and sent as the same bytes. Serializing once and passing
   * the array through is not a micro-optimisation — re-serializing between the
   * two would sign one document and send another, and every request would come
   * back `bad_signature`.
   *
   * The timestamp is taken here, on every call including retries, because a
   * signature is only valid inside the server's 60-second window.
   */
  async postSigned(
    path: string,
    credential: Credential,
    body: Uint8Array,
    abandon?: AbortSignal,
  ): Promise<unknown> {
    const timestamp = Math.floor(Date.now() / 1000);
    const signature = sign(credential.hmacKey, timestamp, body);

    // `abandon` fires when a shutdown has run out of patience. Without it an
    // in-flight request would hold the event loop open for its full timeout
    // *after* the caller was told the flush had given up — and a bounded
    // shutdown that is not actually bounded is the one promise this must keep.
    const signal = abandon
      ? AbortSignal.any([abandon, AbortSignal.timeout(TOTAL_TIMEOUT_MS)])
      : AbortSignal.timeout(TOTAL_TIMEOUT_MS);

    let response: Response;
    try {
      response = await fetch(`${this.baseUrl}${path}`, {
        method: "POST",
        headers: {
          [HEADER_SERVICE_ID]: credential.serviceId,
          [HEADER_TIMESTAMP]: String(timestamp),
          [HEADER_SIGNATURE]: signature,
          "content-type": "application/json",
        },
        body,
        signal,
      });
    } catch (e) {
      // A throw from `fetch` is a genuine transport failure — DNS, refused
      // connection, TLS, timeout — and never a status. Statuses are read below.
      throw RaqeebahError.transport(describeFetchFailure(e));
    }

    let text: string;
    try {
      text = await response.text();
    } catch (e) {
      throw RaqeebahError.transport(
        `could not read the response body: ${describeFetchFailure(e)}`,
      );
    }

    if (response.status >= 200 && response.status < 300) {
      try {
        return JSON.parse(text) as unknown;
      } catch (e) {
        throw RaqeebahError.transport(
          `could not parse the server's response: ${describeFetchFailure(e)}`,
        );
      }
    }

    throw parseError(
      response.status,
      text,
      parseRetryAfter(response.headers.get("retry-after")),
    );
  }
}

/**
 * Reads the server's error envelope, falling back to something usable.
 *
 * Two shapes reach here. Handlers return `{"error", "message"}` JSON; axum's own
 * extractor rejections — a malformed body, a missing content type — return
 * plain text. A reverse proxy in front may return HTML. None of those should
 * turn into a parse failure that hides the status code.
 */
export function parseError(
  status: number,
  body: string,
  retryAfter?: number,
): ServerError {
  try {
    const parsed = JSON.parse(body) as unknown;
    if (
      parsed !== null &&
      typeof parsed === "object" &&
      typeof (parsed as Record<string, unknown>).error === "string" &&
      typeof (parsed as Record<string, unknown>).message === "string"
    ) {
      const envelope = parsed as { error: string; message: string };
      return new ServerError(
        status,
        envelope.error,
        envelope.message,
        retryAfter,
      );
    }
  } catch {
    // Not JSON. Fall through to the summary.
  }

  return new ServerError(status, "", summarise(body), retryAfter);
}

/**
 * Reads `Retry-After` as whole seconds, and refuses to guess.
 *
 * HTTP also permits an absolute date. This server never sends one — it emits an
 * integer clamped to `[1, 60]` — but a proxy in front might, and a date parsed
 * wrongly would be worse than no hint at all, so anything that is not a plain
 * non-negative integer is ignored and the sender falls back to its own backoff.
 *
 * The ceiling is the sender's own `MAX_BACKOFF_MS`. Honouring an arbitrary value
 * would let a broken or hostile intermediary park a sender for hours by
 * answering with one large number.
 */
export function parseRetryAfter(header: string | null): number | undefined {
  const MAX_RETRY_AFTER_SECONDS = 60;

  if (header === null) return undefined;
  // `Number` would accept "1.5", "0x10" and " " — none of which is what the
  // header means.
  if (!/^\s*\d+\s*$/.test(header)) return undefined;

  const seconds = Number.parseInt(header, 10);
  return Number.isFinite(seconds)
    ? Math.min(seconds, MAX_RETRY_AFTER_SECONDS)
    : undefined;
}

/**
 * Keeps an HTML error page from filling the terminal while still showing enough
 * of it to recognise which proxy produced it.
 */
export function summarise(body: string): string {
  const trimmed = body.trim();
  if (trimmed.length === 0) return "the server returned no explanation";

  // By code point, not code unit, so the cut cannot land inside a surrogate
  // pair and produce a lone half.
  const points = [...trimmed];
  if (points.length <= 200) return trimmed;
  return points.slice(0, 200).join("") + "…";
}

/**
 * `fetch` reports a refused connection as a bare "fetch failed" and puts the
 * reason — ECONNREFUSED, ENOTFOUND, a TLS failure — in `cause`. Reporting only
 * the outer message would make every network problem read identically, which is
 * exactly what someone diagnosing one needs to tell apart.
 */
function describeFetchFailure(e: unknown): string {
  if (!(e instanceof Error)) return String(e);
  if (e.name === "TimeoutError") {
    return `the request timed out after ${TOTAL_TIMEOUT_MS}ms`;
  }
  // Told apart from the timeout deliberately. This one is not the server's
  // doing — a shutdown ran out of patience and abandoned the request — and
  // reporting it as a timeout would send someone looking at a healthy server.
  if (e.name === "AbortError") {
    return "the request was abandoned because the shutdown timed out";
  }
  const cause = (e as { cause?: unknown }).cause;
  if (cause instanceof Error && cause.message) {
    return `${e.message}: ${cause.message}`;
  }
  return e.message;
}
