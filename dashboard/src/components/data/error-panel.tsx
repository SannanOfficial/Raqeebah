import type { ReactNode } from "react";
import { AlertTriangleIcon } from "lucide-react";

import { cn } from "@/lib/utils";
import type { ApiErrorCode } from "@/lib/api/client";

/**
 * Plain-language cover for the server's stable error codes.
 *
 * The code itself is always shown too — it is what someone would search the
 * source for, and a sentence that does not name it makes an unfamiliar failure
 * harder to chase rather than easier.
 */
const EXPLANATION: Partial<Record<ApiErrorCode, string>> = {
  forbidden: "Your role does not permit this.",
  feature_unavailable:
    "This search mode needs the pg_trgm extension, which is not installed on the database.",
  rate_limited: "Too many requests. Wait a moment and try again.",
  transport_error:
    "The Raqeebah server could not be reached. Check that it is running.",
  unparseable_response:
    "The server replied with something this dashboard could not read.",
  internal_error: "The server failed while handling this request.",
};

export function ErrorPanel({
  code,
  message,
  title = "Could not load this",
  action,
  className,
}: {
  code?: ApiErrorCode | string;
  message?: string;
  title?: string;
  action?: ReactNode;
  className?: string;
}) {
  const explanation = code
    ? EXPLANATION[code as ApiErrorCode]
    : undefined;

  return (
    <div
      role="alert"
      className={cn("border border-danger/40 bg-surface px-4 py-3", className)}
    >
      <p className="flex items-center gap-2 text-sm font-medium text-danger">
        <AlertTriangleIcon className="size-4 shrink-0" aria-hidden />
        {title}
      </p>
      {explanation ? (
        <p className="mt-1 text-sm text-ink">{explanation}</p>
      ) : null}
      {message ? (
        <p className="mt-1 text-sm text-muted-foreground">{message}</p>
      ) : null}
      {code ? (
        <p className="rq-label mt-2 text-[0.625rem] text-muted-foreground">
          {code}
        </p>
      ) : null}
      {action ? <div className="mt-3">{action}</div> : null}
    </div>
  );
}
