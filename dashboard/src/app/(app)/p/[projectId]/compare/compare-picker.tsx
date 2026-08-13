"use client";

import { MultiSelectFilter } from "@/components/data/multi-select-filter";
import { useFilterUrl } from "@/lib/query/use-filter-url";
import { MAX_PANELS } from "@/lib/query/compare";

export interface PanelOption {
  value: string;
  label: string;
  hint?: string;
}

/**
 * Chooses what goes side by side.
 *
 * `MultiSelectFilter` in single mode: an exclusion is meaningless when the
 * question is "show me these two next to each other".
 */
export function ComparePicker({
  runs,
  services,
  selectedRuns,
  selectedServices,
}: {
  runs: PanelOption[];
  services: PanelOption[];
  selectedRuns: string[];
  selectedServices: string[];
}) {
  const { apply } = useFilterUrl();

  const total = selectedRuns.length + selectedServices.length;

  return (
    <div className="flex flex-wrap items-end gap-2">
      <MultiSelectFilter
        className="w-64"
        label="Runs"
        noun="run"
        emptyLabel="Pick runs"
        singleMode
        options={runs}
        filter={{ values: selectedRuns, mode: "include" }}
        onChange={(next) => apply({ run: next.values })}
      />

      <MultiSelectFilter
        className="w-64"
        label="Services"
        noun="service"
        emptyLabel="Pick services"
        singleMode
        options={services}
        filter={{ values: selectedServices, mode: "include" }}
        onChange={(next) => apply({ service: next.values })}
      />

      <p className="pb-2 text-xs text-muted-foreground">
        {total === 0
          ? "Nothing selected."
          : total > MAX_PANELS
            ? `Showing the first ${MAX_PANELS}; the rest are too narrow to read.`
            : `${total} of ${MAX_PANELS}`}
      </p>
    </div>
  );
}
