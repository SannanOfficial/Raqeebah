"use client";

import { useState, useTransition } from "react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import type { Route } from "next";
import { SearchIcon, SlidersHorizontalIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { FilterChips } from "@/components/data/filter-chips";
import { NativeSelect } from "@/components/ui/native-select";
import { EVENT_STATUSES, type ServiceRecord } from "@/lib/api/types";
import {
  DEFAULT_RANGE,
  MIN_SEARCH_LENGTH,
  RANGE_PRESETS,
  type EventFilters,
} from "@/lib/query/filters";

export function EventFiltersBar({
  services,
  filters,
  tooShort,
}: {
  services: ServiceRecord[];
  filters: EventFilters;
  tooShort: boolean;
}) {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const [, startTransition] = useTransition();
  const [advanced, setAdvanced] = useState(
    Boolean(filters.metadata || filters.contains),
  );

  // Filters live in the URL so a view can be sent to someone else. The cursor
  // deliberately does not: it is keyset and forward-only, so a pasted cursor
  // means nothing to the recipient and goes stale as events arrive.
  function apply(changes: Record<string, string | undefined>) {
    const next = new URLSearchParams(searchParams.toString());
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined || value === "") next.delete(key);
      else next.set(key, value);
    }
    startTransition(() => {
      // Cast: the path comes from usePathname, so it is by construction a real
      // route — typedRoutes just cannot prove it of a runtime string.
      router.replace(`${pathname}?${next.toString()}` as Route, {
        scroll: false,
      });
    });
  }

  function onSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    apply({
      q: String(data.get("q") ?? "").trim() || undefined,
      contains: String(data.get("contains") ?? "").trim() || undefined,
      metadata: String(data.get("metadata") ?? "").trim() || undefined,
    });
  }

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

        <div className="w-36">
          <Label htmlFor="status" className="rq-label text-[0.625rem]">
            Status
          </Label>
          <NativeSelect
            id="status"
            className="mt-1"
            value={filters.status ?? ""}
            onChange={(e) => apply({ status: e.target.value || undefined })}
          >
            <option value="">Any status</option>
            {EVENT_STATUSES.map((status) => (
              <option key={status} value={status}>
                {status}
              </option>
            ))}
          </NativeSelect>
        </div>

        <div className="w-48">
          <Label htmlFor="service" className="rq-label text-[0.625rem]">
            Service
          </Label>
          <NativeSelect
            id="service"
            className="mt-1"
            value={filters.service_id ?? ""}
            onChange={(e) => apply({ service: e.target.value || undefined })}
          >
            <option value="">All services</option>
            {services.map((service) => (
              <option key={service.id} value={service.id}>
                {service.process_name}
                {service.revoked ? " (revoked)" : ""}
              </option>
            ))}
          </NativeSelect>
        </div>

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
              <p className="mt-1 text-xs text-muted-foreground">
                Slower than search, and matches inside words — search stems, so
                it finds <code className="rq-data">connected</code> for{" "}
                <code className="rq-data">connect</code> but not{" "}
                <code className="rq-data">reconnecting</code>.
              </p>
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
              <p className="mt-1 text-xs text-muted-foreground">
                A JSON object. Matches events whose metadata contains every key
                and value given.
              </p>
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
          filters.status && { key: "status", label: filters.status },
          filters.run_id && { key: "run", label: `run: ${filters.run_id}` },
          filters.service_id && {
            key: "service",
            label:
              services.find((s) => s.id === filters.service_id)?.process_name ??
              "service",
          },
          filters.range !== DEFAULT_RANGE && {
            key: "range",
            label: RANGE_PRESETS[filters.range].label,
          },
          filters.time_source !== "sender" && {
            key: "time",
            label: "by received time",
          },
        ]}
        onClear={(key) => apply({ [key]: undefined })}
        onClearAll={() =>
          startTransition(() =>
            router.replace(pathname as Route, { scroll: false }),
          )
        }
      />
    </section>
  );
}
