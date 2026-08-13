"use client";

import { useState } from "react";
import { SearchIcon, SlidersHorizontalIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { FilterChips, setFilterChip } from "@/components/data/filter-chips";
import { MultiSelectFilter } from "@/components/data/multi-select-filter";
import { NativeSelect } from "@/components/ui/native-select";
import {
  EVENT_STATUSES,
  SEARCH_FIELDS,
  type SearchField,
  type ServiceRecord,
} from "@/lib/api/types";
import {
  DEFAULT_RANGE,
  DEFAULT_SEARCH_FIELDS,
  MIN_SEARCH_LENGTH,
  RANGE_PRESETS,
  type EventFilters,
} from "@/lib/query/filters";
import { useFilterUrl } from "@/lib/query/use-filter-url";

const FIELD_LABEL: Record<SearchField, string> = {
  message: "Message",
  metadata: "Metadata",
  run_id: "Run ID",
  id: "Event ID",
};

/**
 * What each field does with the term, where it is not obvious from the name.
 *
 * Metadata is the one worth stating: the same box means containment or text
 * depending on what is typed, and nothing on screen would otherwise say so.
 */
const FIELD_HINT: Partial<Record<SearchField, string>> = {
  metadata: "JSON object matches exactly",
  id: "full id, or a prefix in substring mode",
};

export function EventFiltersBar({
  services,
  filters,
  tooShort,
  trigram,
  notes = [],
}: {
  services: ServiceRecord[];
  filters: EventFilters;
  tooShort: boolean;
  /** Whether this database can do substring search at all. */
  trigram: boolean;
  /** Anything else worth saying about how the current query was interpreted. */
  notes?: string[];
}) {
  const { apply, applySet, clear, clearAll } = useFilterUrl();
  const [advanced, setAdvanced] = useState(false);

  function onSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    apply({ q: String(data.get("q") ?? "").trim() || undefined });
  }

  const serviceName = (id: string) =>
    services.find((s) => s.id === id)?.process_name ?? id.slice(0, 8);

  const messages = [
    tooShort
      ? `Search needs at least ${MIN_SEARCH_LENGTH} characters — showing unfiltered results.`
      : null,
    ...notes,
  ].filter((m): m is string => m !== null);

  const defaultFields =
    filters.fields.length === DEFAULT_SEARCH_FIELDS.length &&
    filters.fields[0] === DEFAULT_SEARCH_FIELDS[0];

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
              placeholder={
                filters.mode === "substring"
                  ? "Substring, including inside words"
                  : "Whole words, any order"
              }
              className="pl-7"
            />
          </div>
        </div>

        {/*
          A plain array in the URL rather than a SetFilter: `fields_not` would
          be meaningless, and leaving it parseable would let a hand-typed URL
          express a question the server has no answer for. Adapted to the
          control's shape here rather than in the parser.
        */}
        <MultiSelectFilter
          className="w-44"
          label="Search in"
          noun="field"
          emptyLabel="Message"
          singleMode
          options={SEARCH_FIELDS.map((field) => ({
            value: field,
            label: FIELD_LABEL[field],
            hint: FIELD_HINT[field],
          }))}
          filter={{ values: filters.fields, mode: "include" }}
          onChange={(next) =>
            // An empty selection is not a question, so it falls back rather
            // than sending a search with nothing to match against.
            apply({
              fields: next.values.length
                ? next.values
                : DEFAULT_SEARCH_FIELDS,
            })
          }
        />

        <div className="w-40">
          <Label htmlFor="mode" className="rq-label text-[0.625rem]">
            Match
          </Label>
          <NativeSelect
            id="mode"
            className="mt-1"
            value={filters.mode}
            disabled={!trigram}
            title={
              trigram
                ? undefined
                : "Substring search needs the pg_trgm extension, which is not installed on this database."
            }
            onChange={(e) => apply({ mode: e.target.value })}
          >
            <option value="words">Whole words</option>
            <option value="substring">Substring</option>
          </NativeSelect>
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

      {messages.length > 0 ? (
        <div
          role="status"
          className="border-t border-rule px-2.5 py-2 text-xs text-muted-foreground"
        >
          {messages.map((message) => (
            <p key={message}>{message}</p>
          ))}
        </div>
      ) : null}

      <FilterChips
        chips={[
          // One chip for the term, clearing the fields and mode with it — the
          // three are one question and leaving two behind would be a filter
          // nothing on screen explains.
          filters.search && {
            key: "q",
            label: `search: ${filters.search}`,
            clears: ["q", "fields", "mode"],
          },
          filters.search &&
            !defaultFields && {
              key: "fields",
              label: `in: ${filters.fields.map((f) => FIELD_LABEL[f]).join(", ")}`,
              clears: ["fields"],
            },
          filters.search &&
            filters.mode === "substring" && {
              key: "mode",
              label: "substring",
              clears: ["mode"],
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
