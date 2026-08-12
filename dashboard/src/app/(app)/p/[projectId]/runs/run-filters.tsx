"use client";

import { SearchIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect } from "@/components/ui/native-select";
import { FilterChips, setFilterChip } from "@/components/data/filter-chips";
import { MultiSelectFilter } from "@/components/data/multi-select-filter";
import { RUN_OUTCOMES, type RunOutcome, type ServiceRecord } from "@/lib/api/types";
import {
  DEFAULT_RANGE,
  OUTCOME_FILTER_LABEL,
  RANGE_PRESETS,
  type RunFilters,
} from "@/lib/query/filters";
import { useFilterUrl } from "@/lib/query/use-filter-url";

export function RunFiltersBar({
  services,
  filters,
}: {
  services: ServiceRecord[];
  filters: RunFilters;
}) {
  const { apply, applySet, clear, clearAll } = useFilterUrl();

  const serviceName = (id: string) =>
    services.find((s) => s.id === id)?.process_name ?? id.slice(0, 8);

  return (
    <section className="border border-rule">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const data = new FormData(event.currentTarget);
          apply({ q: String(data.get("q") ?? "").trim() || undefined });
        }}
        className="flex flex-wrap items-end gap-2 p-2.5"
      >
        <div className="min-w-56 flex-1">
          <Label htmlFor="q" className="rq-label text-[0.625rem]">
            Search
          </Label>
          <div className="relative mt-1">
            <SearchIcon
              aria-hidden
              className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground"
            />
            <Input
              id="q"
              name="q"
              defaultValue={filters.search ?? ""}
              placeholder="Runs containing this text"
              className="pl-7"
            />
          </div>
        </div>

        <MultiSelectFilter
          className="w-52"
          label="Outcome"
          noun="outcome"
          emptyLabel="Any outcome"
          options={RUN_OUTCOMES.map((outcome) => ({
            value: outcome,
            label: OUTCOME_FILTER_LABEL[outcome],
          }))}
          filter={filters.outcome}
          onChange={(next) => applySet("outcome", next)}
        />

        <MultiSelectFilter
          className="w-52"
          label="Service"
          noun="service"
          emptyLabel="All services"
          options={services.map((service) => ({
            value: service.id,
            label: service.process_name,
            hint: service.revoked ? "revoked" : undefined,
          }))}
          filter={filters.service}
          onChange={(next) => applySet("service", next)}
        />

        <div className="w-40">
          <Label htmlFor="range" className="rq-label text-[0.625rem]">
            Range
          </Label>
          <NativeSelect
            id="range"
            className="mt-1"
            value={filters.range}
            onChange={(e) => apply({ range: e.target.value })}
          >
            {Object.entries(RANGE_PRESETS).map(([key, preset]) => (
              <option key={key} value={key}>
                {preset.label}
              </option>
            ))}
          </NativeSelect>
        </div>

        <Button type="submit" variant="outline">
          Apply
        </Button>
      </form>

      <FilterChips
        chips={[
          filters.search && { key: "q", label: `search: ${filters.search}` },
          setFilterChip(
            "outcome",
            filters.outcome,
            (v) => OUTCOME_FILTER_LABEL[v as RunOutcome] ?? v,
          ),
          setFilterChip("service", filters.service, serviceName),
          filters.range !== DEFAULT_RANGE && {
            key: "range",
            label: RANGE_PRESETS[filters.range].label,
          },
        ]}
        onClear={clear}
        onClearAll={clearAll}
      />
    </section>
  );
}
