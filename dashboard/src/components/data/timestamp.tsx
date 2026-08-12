"use client";

import { cn } from "@/lib/utils";
import { formatLocal, formatRelative, formatUtc } from "@/lib/format";
import { useMounted } from "@/lib/use-mounted";

/**
 * Renders a timestamp in the reader's timezone without a hydration mismatch.
 *
 * The server has no idea what timezone the reader is in, so the first paint is
 * UTC and it switches to local once mounted. Formatting locally on the first
 * client render instead would produce markup that differs from the server's
 * and React would discard the tree.
 */
export function Timestamp({
  value,
  relative = false,
  className,
}: {
  value: string;
  relative?: boolean;
  className?: string;
}) {
  const mounted = useMounted();

  const display = !mounted
    ? formatUtc(value)
    : relative
      ? formatRelative(value)
      : formatLocal(value);

  return (
    <time
      dateTime={value}
      title={mounted ? `${formatLocal(value)} · ${formatUtc(value)}` : value}
      className={cn("rq-data", className)}
    >
      {display}
    </time>
  );
}
