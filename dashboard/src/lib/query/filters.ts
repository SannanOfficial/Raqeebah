import {
  EVENT_STATUSES,
  RUN_OUTCOMES,
  type EventStatus,
  type RunOutcome,
  type TimeSource,
} from "@/lib/api/types";
import { DEFAULT_LIMIT, MAX_LIMIT } from "@/lib/constants";

// Re-exported so filter code has one import for everything it needs.
export { DEFAULT_LIMIT, MIN_SEARCH_LENGTH } from "@/lib/constants";

/**
 * `searchParams` values are `string | string[] | undefined` — a repeated key
 * arrives as an array. Taking the first is the only sane reading of
 * `?status=log&status=init` for a single-valued filter, and it stops an array
 * reaching a place that expects a string.
 */
export type RawParams = Record<string, string | string[] | undefined>;

export function one(value: string | string[] | undefined): string | undefined {
  const first = Array.isArray(value) ? value[0] : value;
  const trimmed = first?.trim();
  return trimmed ? trimmed : undefined;
}

/** Named windows, so a filter reads as intent rather than a pair of instants. */
export const RANGE_PRESETS = {
  "1h": { label: "Last hour", hours: 1 },
  "24h": { label: "Last 24 hours", hours: 24 },
  "7d": { label: "Last 7 days", hours: 24 * 7 },
  "30d": { label: "Last 30 days", hours: 24 * 30 },
  all: { label: "All time", hours: null },
} as const;

export type RangeKey = keyof typeof RANGE_PRESETS;

export const DEFAULT_RANGE: RangeKey = "7d";

export function isRangeKey(value: string | undefined): value is RangeKey {
  return value !== undefined && value in RANGE_PRESETS;
}

/**
 * Turns a preset into the `from` the API wants.
 *
 * "All time" sends nothing, and the server then applies its own 30-day
 * default — so it is not really all time. The UI has to say so rather than
 * quietly returning a month and calling it everything.
 */
export function rangeToFrom(range: RangeKey): string | undefined {
  const preset = RANGE_PRESETS[range];
  if (preset.hours === null) return undefined;
  return windowStart(preset.hours);
}

/** An ISO timestamp `hours` in the past. */
export function windowStart(hours: number): string {
  return new Date(Date.now() - hours * 3600_000).toISOString();
}

export interface EventFilters {
  service_id?: string;
  run_id?: string;
  status?: EventStatus;
  search?: string;
  contains?: string;
  metadata?: string;
  range: RangeKey;
  time_source: TimeSource;
  limit: number;
}


function parseTimeSource(value: string | undefined): TimeSource {
  return value === "received" ? "received" : "sender";
}

function parseLimit(value: string | undefined): number {
  const n = Number(value);
  // The server clamps anyway; doing it here keeps the control honest about
  // what it will actually get.
  return Number.isFinite(n)
    ? Math.min(MAX_LIMIT, Math.max(1, Math.trunc(n)))
    : DEFAULT_LIMIT;
}

export function parseEventFilters(params: RawParams): EventFilters {
  const status = one(params.status);
  const range = one(params.range);

  return {
    service_id: one(params.service),
    run_id: one(params.run),
    status: EVENT_STATUSES.includes(status as EventStatus)
      ? (status as EventStatus)
      : undefined,
    search: one(params.q),
    contains: one(params.contains),
    metadata: one(params.metadata),
    range: isRangeKey(range) ? range : DEFAULT_RANGE,
    time_source: parseTimeSource(one(params.time)),
    limit: parseLimit(one(params.limit)),
  };
}

/**
 * How outcomes are named in the filter control.
 *
 * "Open" is deliberately spelled out. It does not mean running — a run with no
 * terminal event may be in progress, abandoned, or a process that never
 * terminates by design, and the data cannot tell them apart.
 */
export const OUTCOME_FILTER_LABEL: Record<RunOutcome, string> = {
  succeeded: "Succeeded",
  failed: "Failed",
  open: "No terminal event",
};

export interface RunFilters {
  service_id?: string;
  outcome?: RunOutcome;
  search?: string;
  contains?: string;
  metadata?: string;
  range: RangeKey;
  time_source: TimeSource;
  limit: number;
}

export function parseRunFilters(params: RawParams): RunFilters {
  const outcome = one(params.outcome);
  const range = one(params.range);

  return {
    service_id: one(params.service),
    outcome: RUN_OUTCOMES.includes(outcome as RunOutcome)
      ? (outcome as RunOutcome)
      : undefined,
    search: one(params.q),
    contains: one(params.contains),
    metadata: one(params.metadata),
    range: isRangeKey(range) ? range : DEFAULT_RANGE,
    time_source: parseTimeSource(one(params.time)),
    limit: parseLimit(one(params.limit)),
  };
}

/**
 * A stable string identifying the current filter set.
 *
 * Used as a React key so the client table discards its appended pages when the
 * query changes. Without it, "load more" results from the previous filter stay
 * on screen under the new one.
 */
export function filterKey(filters: EventFilters | RunFilters): string {
  return JSON.stringify(filters);
}

/** True once any filter departs from the defaults. */
export function hasActiveFilters(filters: EventFilters | RunFilters): boolean {
  return Boolean(
    filters.service_id ||
      filters.search ||
      filters.contains ||
      filters.metadata ||
      ("status" in filters && filters.status) ||
      ("outcome" in filters && filters.outcome) ||
      ("run_id" in filters && filters.run_id) ||
      filters.range !== DEFAULT_RANGE ||
      filters.time_source !== "sender",
  );
}
