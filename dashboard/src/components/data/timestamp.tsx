"use client";

import { useSyncExternalStore } from "react";

import { cn } from "@/lib/utils";
import { formatLocal, formatRelative, formatUtc } from "@/lib/format";

// A store that answers "has this hydrated yet". Nothing ever changes, so
// subscribe is a no-op; the value differs only between the two snapshots.
const noopSubscribe = () => () => {};
const clientSnapshot = () => true;
const serverSnapshot = () => false;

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
  const mounted = useSyncExternalStore(
    noopSubscribe,
    clientSnapshot,
    serverSnapshot,
  );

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
