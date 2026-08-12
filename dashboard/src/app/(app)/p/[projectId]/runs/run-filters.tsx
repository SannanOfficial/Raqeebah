"use client";

import { useTransition } from "react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import type { Route } from "next";
import { SearchIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect } from "@/components/ui/native-select";
import { FilterChips } from "@/components/data/filter-chips";
import { RUN_OUTCOMES, type ServiceRecord } from "@/lib/api/types";
import {
  DEFAULT_RANGE,
  OUTCOME_FILTER_LABEL,
  RANGE_PRESETS,
  type RunFilters,
} from "@/lib/query/filters";

export function RunFiltersBar({
  services,
  filters,
}: {
  services: ServiceRecord[];
  filters: RunFilters;
}) {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const [, startTransition] = useTransition();

  function apply(changes: Record<string, string | undefined>) {
    const next = new URLSearchParams(searchParams.toString());
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined || value === "") next.delete(key);
      else next.set(key, value);
    }
    startTransition(() => {
      router.replace(`${pathname}?${next.toString()}` as Route, {
        scroll: false,
      });
    });
  }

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

        <div className="w-48">
          <Label htmlFor="outcome" className="rq-label text-[0.625rem]">
            Outcome
          </Label>
          <NativeSelect
            id="outcome"
            className="mt-1"
            value={filters.outcome ?? ""}
            onChange={(e) => apply({ outcome: e.target.value || undefined })}
          >
            <option value="">Any outcome</option>
            {RUN_OUTCOMES.map((outcome) => (
              <option key={outcome} value={outcome}>
                {OUTCOME_FILTER_LABEL[outcome]}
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
      </form>

      <FilterChips
        chips={[
          filters.search && { key: "q", label: `search: ${filters.search}` },
          filters.outcome && {
            key: "outcome",
            label: OUTCOME_FILTER_LABEL[filters.outcome],
          },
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
