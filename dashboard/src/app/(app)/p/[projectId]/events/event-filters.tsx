"use client";

import { useState } from "react";
import { SearchIcon, SlidersHorizontalIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { FilterChips, setFilterChip } from "@/components/data/filter-chips";
import { MultiSelectFilter } from "@/components/data/multi-select-filter";
import { NativeSelect } from "@/components/ui/native-select";
import { EVENT_STATUSES, type ServiceRecord } from "@/lib/api/types";
import {
  DEFAULT_RANGE,
  MIN_SEARCH_LENGTH,
  RANGE_PRESETS,
  type EventFilters,
} from "@/lib/query/filters";
import { useFilterUrl } from "@/lib/query/use-filter-url";

export function EventFiltersBar({
  services,
  filters,
  tooShort,
}: {
  services: ServiceRecord[];
  filters: EventFilters;
  tooShort: boolean;
}) {
  const { apply, applySet, clear, clearAll } = useFilterUrl();
  const [advanced, setAdvanced] = useState(
    Boolean(filters.metadata || filters.contains),
  );

  function onSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    apply({
      q: String(data.get("q") ?? "").trim() || undefined,
      contains: String(data.get("contains") ?? "").trim() || undefined,
      metadata: String(data.get("metadata") ?? "").trim() || undefined,
    });
  }

  const serviceName = (id: string) =>
    services.find((s) => s.id === id)?.process_name ?? id.slice(0, 8);

  return (
    <section className="border border-rule">
      <form onSubmit={onSubmit} className="flex flex-wrap items-end gap-2 p-2.5">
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
              placeholder="Whole words, any order"
              className="pl-7"
            />
          </div>
        </div>

        <MultiSelectFilter
          className="w-40"
          label="Status"
          noun="status"
          nounPlural="statuses"
          emptyLabel="Any status"
          options={EVENT_STATUSES.map((status) => ({
            value: status,
            label: status,
          }))}
          filter={filters.status}
          onChange={(next) => applySet("status", next)}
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

        <Button
          type="button"
          variant="ghost"
          size="icon"
          aria-expanded={advanced}
          aria-label="More filters"
          title="More filters"
          onClick={() => setAdvanced((v) => !v)}
        >
          <SlidersHorizontalIcon aria-hidden />
        </Button>

        {advanced ? (
          <div className="flex w-full flex-wrap items-end gap-2 border-t border-rule pt-2.5">
            <div className="min-w-56 flex-1">
              <Label htmlFor="contains" className="rq-label text-[0.625rem]">
                Contains
              </Label>
              <Input
                id="contains"
                name="contains"
                defaultValue={filters.contains ?? ""}
                placeholder="Substring, including inside words"
                className="mt-1"
              />
            </div>

            <div className="min-w-56 flex-1">
              <Label htmlFor="metadata" className="rq-label text-[0.625rem]">
                Metadata
              </Label>
              <Input
                id="metadata"
                name="metadata"
                defaultValue={filters.metadata ?? ""}
                placeholder='{"customer_id":"123"}'
                className="mt-1 font-mono text-xs"
              />
            </div>

            <div className="w-44">
              <Label htmlFor="time" className="rq-label text-[0.625rem]">
                Order by
              </Label>
              <NativeSelect
                id="time"
                className="mt-1"
                value={filters.time_source}
                onChange={(e) => apply({ time: e.target.value })}
              >
                <option value="sender">Time claimed by sender</option>
                <option value="received">Time received by server</option>
              </NativeSelect>
            </div>
          </div>
        ) : null}
      </form>

      {tooShort ? (
        <p
          role="status"
          className="border-t border-rule px-2.5 py-2 text-xs text-muted-foreground"
        >
          Search needs at least {MIN_SEARCH_LENGTH} characters — showing
          unfiltered results.
        </p>
      ) : null}

      <FilterChips
        chips={[
          filters.search && { key: "q", label: `search: ${filters.search}` },
          filters.contains && {
            key: "contains",
            label: `contains: ${filters.contains}`,
          },
          filters.metadata && {
            key: "metadata",
            label: `metadata: ${filters.metadata}`,
          },
          setFilterChip("status", filters.status, (v) => v),
          filters.run_id && { key: "run", label: `run: ${filters.run_id}` },
          setFilterChip("service", filters.service, serviceName),
          filters.range !== DEFAULT_RANGE && {
            key: "range",
            label: RANGE_PRESETS[filters.range].label,
          },
          filters.time_source !== "sender" && {
            key: "time",
            label: "by received time",
          },
        ]}
        onClear={clear}
        onClearAll={clearAll}
      />
    </section>
  );
}
