import {
    EVENT_STATUSES,
    RUN_OUTCOMES,
    SEARCH_FIELDS,
    type MatchMode,
    type RunOutcome,
    type SearchField,
    type TimeSource,
} from "@/lib/api/types";
import { DEFAULT_LIMIT, MAX_LIMIT } from "@/lib/constants";

// Re-exported so filter code has one import for everything it needs.
export { DEFAULT_LIMIT, MIN_SEARCH_LENGTH } from "@/lib/constants";

/**
 * `searchParams` values are `string | string[] | undefined` — a repeated key
 * arrives as an array.
 */
export type RawParams = Record<string, string | string[] | undefined>;

export function one(value: string | string[] | undefined): string | undefined {
    const first = Array.isArray(value) ? value[0] : value;
    const trimmed = first?.trim();
    return trimmed ? trimmed : undefined;
}

/** Every value of a repeated key, empties dropped. */
export function many(value: string | string[] | undefined): string[] {
    const values =
        value === undefined ? [] : Array.isArray(value) ? value : [value];
    return values.map((v) => v.trim()).filter((v) => v !== "");
}

/**
 * A categorical filter: a set of values, either included or excluded.
 *
 * The two are mutually exclusive by construction. Including two values already
 * excludes everything else, so a filter that was both would describe a question
 * nobody asks, and the URL would stop being self-explanatory.
 */
export interface SetFilter {
    values: string[];
    mode: "include" | "exclude";
}

export const EMPTY_FILTER: SetFilter = { values: [], mode: "include" };

/** Reads `?status=a&status=b` or `?status_not=a` into one filter. */
export function parseSetFilter(params: RawParams, key: string): SetFilter {
    const excluded = many(params[`${key}_not`]);
    if (excluded.length > 0) return { values: excluded, mode: "exclude" };
    return { values: many(params[key]), mode: "include" };
}

/**
 * The two parameters a filter owns — `status` and `status_not`.
 *
 * Both are always present, and the unused one is explicitly `undefined`.
 * Emitting only the active side would leave the other behind on a URL that
 * already had it, so switching from include to exclude would apply both.
 *
 * The same function serves the browser URL and the API query; only the key
 * differs (`service` in the address bar, `service_id` on the wire).
 */
export function encodeSetFilter<K extends string>(
    key: K,
    filter: SetFilter,
): { [P in K | `${K}_not`]?: string[] } {
    const active = filter.values.filter((v) => v !== "");
    const include = filter.mode === "include" && active.length > 0;
    const exclude = filter.mode === "exclude" && active.length > 0;

    return {
        [key]: include ? active : undefined,
        [`${key}_not`]: exclude ? active : undefined,
    } as { [P in K | `${K}_not`]?: string[] };
}

export function isFilterActive(filter: SetFilter): boolean {
    return filter.values.length > 0;
}

/** What a page hands the client table to rebuild its own request with. */
export type UrlParams = Record<string, string | string[] | undefined>;

/**
 * `append` for arrays, so a multi-valued filter survives the round trip. `set`
 * would keep the last value only, and page two would be filtered more narrowly
 * than page one.
 */
export function toSearchParams(
    params: UrlParams,
    base?: URLSearchParams,
): URLSearchParams {
    const search = new URLSearchParams(base);
    for (const [key, value] of Object.entries(params)) {
        if (value === undefined || value === "") continue;
        if (Array.isArray(value)) {
            for (const item of value) if (item !== "") search.append(key, item);
            continue;
        }
        search.append(key, value);
    }
    return search;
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
 * "All time" sends nothing, and the server then applies its own 30-day
 * default — so it is not really all time. The UI has to say so rather than
 * quietly returning a month and calling it everything.
 */
export function rangeToFrom(range: RangeKey): string | undefined {
    const preset = RANGE_PRESETS[range];
    if (preset.hours === null) return undefined;
    return windowStart(preset.hours);
}

/**
 * An ISO timestamp `hours` in the past.
 *
 * `toISOString` ends in `Z`. A `+00:00` offset would not survive the round
 * trip, because form decoding reads `+` as a space.
 */
export function windowStart(hours: number): string {
    return new Date(Date.now() - hours * 3600_000).toISOString();
}

function parseTimeSource(value: string | undefined): TimeSource {
    return value === "received" ? "received" : "sender";
}

function parseLimit(value: string | undefined): number {
    const n = Number(value);
    return Number.isFinite(n)
        ? Math.min(MAX_LIMIT, Math.max(1, Math.trunc(n)))
        : DEFAULT_LIMIT;
}

function validSubset<T extends string>(
    filter: SetFilter,
    allowed: readonly T[],
): SetFilter {
    return {
        ...filter,
        values: filter.values.filter((v) => allowed.includes(v as T)),
    };
}

export const DEFAULT_SEARCH_FIELDS: SearchField[] = ["message"];

export interface EventFilters {
    service: SetFilter;
    status: SetFilter;
    run_id?: string;
    search?: string;
    /** Never empty — an empty field set is not a question the server can answer. */
    fields: SearchField[];
    mode: MatchMode;
    range: RangeKey;
    time_source: TimeSource;
    limit: number;
}

export function parseEventFilters(params: RawParams): EventFilters {
    const range = one(params.range);

    const parsedFields = many(params.fields).filter((f): f is SearchField =>
        SEARCH_FIELDS.includes(f as SearchField),
    );

    // `?contains=` and `?metadata=` are no longer emitted, but a link saved
    // before the field selector existed has to keep meaning what its author
    // meant. `contains` was a substring search of the message; `metadata` was a
    // search of the metadata. Both are now that term with those fields chosen.
    const legacyContains = one(params.contains);
    const legacyMetadata = one(params.metadata);

    const fields = parsedFields.length
        ? parsedFields
        : legacyMetadata
          ? (["metadata"] as SearchField[])
          : DEFAULT_SEARCH_FIELDS;

    const mode =
        one(params.mode) === "substring" ||
        (legacyContains !== undefined && parsedFields.length === 0)
            ? "substring"
            : "words";

    return {
        service: parseSetFilter(params, "service"),
        status: validSubset(parseSetFilter(params, "status"), EVENT_STATUSES),
        run_id: one(params.run),
        search: one(params.q) ?? legacyContains ?? legacyMetadata,
        fields,
        mode,
        range: isRangeKey(range) ? range : DEFAULT_RANGE,
        time_source: parseTimeSource(one(params.time)),
        limit: parseLimit(one(params.limit)),
    };
}

/**
 * "Open" is spelled out. It does not mean running — a run with no terminal
 * event may be in progress, abandoned, or a process that never terminates by
 * design, and the data cannot tell them apart.
 *
 * "Ended" is the one next to it: a terminal event arrived and declined to
 * judge the run.
 */
export const OUTCOME_FILTER_LABEL: Record<RunOutcome, string> = {
    succeeded: "Succeeded",
    failed: "Failed",
    finished: "Ended",
    open: "No terminal event",
};

export interface RunFilters {
    service: SetFilter;
    outcome: SetFilter;
    search?: string;
    contains?: string;
    metadata?: string;
    range: RangeKey;
    time_source: TimeSource;
    limit: number;
}

export function parseRunFilters(params: RawParams): RunFilters {
    const range = one(params.range);

    return {
        service: parseSetFilter(params, "service"),
        outcome: validSubset(parseSetFilter(params, "outcome"), RUN_OUTCOMES),
        search: one(params.q),
        contains: one(params.contains),
        metadata: one(params.metadata),
        range: isRangeKey(range) ? range : DEFAULT_RANGE,
        time_source: parseTimeSource(one(params.time)),
        limit: parseLimit(one(params.limit)),
    };
}

export interface AuditFilters {
    action: SetFilter;
    actor: SetFilter;
    range: RangeKey;
    limit: number;
}

/**
 * The server's token for an entry with no actor. Mirrors `audit::NO_ACTOR` —
 * `actor_email = ANY(…)` can never match NULL, so without it the entries with
 * no account behind them cannot be asked for.
 */
export const NO_ACTOR = "none";

export const AUDIT_DEFAULT_RANGE: RangeKey = "30d";

export function parseAuditFilters(params: RawParams): AuditFilters {
    const range = one(params.range);
    return {
        action: parseSetFilter(params, "action"),
        actor: parseSetFilter(params, "actor"),
        range: isRangeKey(range) ? range : AUDIT_DEFAULT_RANGE,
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
export function filterKey(filters: object): string {
    return JSON.stringify(filters);
}
