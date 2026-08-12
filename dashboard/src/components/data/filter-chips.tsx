"use client";

import { XIcon } from "lucide-react";

type Chip = { key: string; label: string };

/**
 * Shows what is currently narrowing the results, and lets each be dropped.
 *
 * Worth the space on a view where an empty table has two very different
 * causes: nothing happened, or a filter set three screens ago is still on.
 */
export function FilterChips({
  chips,
  onClear,
  onClearAll,
}: {
  chips: (Chip | false | undefined | "")[];
  onClear: (key: string) => void;
  onClearAll: () => void;
}) {
  const active = chips.filter((chip): chip is Chip => Boolean(chip));
  if (active.length === 0) return null;

  return (
    <div className="flex flex-wrap items-center gap-1.5 border-t border-rule px-2.5 py-2">
      <span className="rq-label text-[0.625rem] text-muted-foreground">
        Filtered
      </span>
      {active.map((chip) => (
        <button
          key={chip.key}
          type="button"
          onClick={() => onClear(chip.key)}
          aria-label={`Remove filter ${chip.label}`}
          className="rq-data inline-flex max-w-64 items-center gap-1 border border-rule px-1.5 py-0.5 text-xs transition-colors hover:border-danger hover:text-danger"
        >
          <span className="truncate">{chip.label}</span>
          <XIcon className="size-3 shrink-0" aria-hidden />
        </button>
      ))}
      {active.length > 1 ? (
        <button
          type="button"
          onClick={onClearAll}
          className="rq-label px-1 text-[0.625rem] text-muted-foreground underline decoration-rule underline-offset-2 transition-colors hover:text-ink"
        >
          Clear all
        </button>
      ) : null}
    </div>
  );
}
