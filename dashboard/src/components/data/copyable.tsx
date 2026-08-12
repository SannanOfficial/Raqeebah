"use client";

import { useState } from "react";
import { CheckIcon, CopyIcon } from "lucide-react";

import { cn } from "@/lib/utils";

/**
 * A truncated identifier that can be copied whole.
 *
 * Ids and hashes are long enough that showing them in full destroys a table
 * layout, but they are also exactly what someone needs to paste into a query
 * or a ticket. Truncating the display while copying the whole value is the
 * only way to have both.
 */
export function Copyable({
  value,
  display,
  className,
  label = "identifier",
}: {
  value: string;
  display?: string;
  className?: string;
  label?: string;
}) {
  const [copied, setCopied] = useState(false);

  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      // Clipboard access can be refused; the title attribute still carries the
      // full value for manual selection.
    }
  }

  return (
    <button
      type="button"
      onClick={copy}
      title={value}
      aria-label={copied ? `${label} copied` : `Copy ${label}: ${value}`}
      className={cn(
        "rq-data group inline-flex max-w-full items-center gap-1 text-left transition-colors hover:text-flood",
        className,
      )}
    >
      <span className="truncate">{display ?? value}</span>
      {copied ? (
        <CheckIcon className="size-3 shrink-0 text-success" aria-hidden />
      ) : (
        <CopyIcon
          className="size-3 shrink-0 opacity-0 transition-opacity group-hover:opacity-60 group-focus-visible:opacity-60"
          aria-hidden
        />
      )}
    </button>
  );
}
