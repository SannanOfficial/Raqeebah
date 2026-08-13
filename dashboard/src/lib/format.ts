import type { EventStatus, RunOutcome } from "@/lib/api/types";

/** Enough of a uuid to recognise, with the whole value kept for the title. */
export function shortId(id: string, length = 8): string {
  return id.slice(0, length);
}

export function shortHash(hash: string, length = 12): string {
  return hash.slice(0, length);
}

/**
 * Formats in UTC, deterministically.
 *
 * Used for the server-rendered pass. Anything locale- or timezone-dependent
 * differs between server and client and produces a hydration mismatch, so the
 * switch to local time happens only after mount.
 */
export function formatUtc(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toISOString().replace("T", " ").replace(/\.\d+Z$/, "Z");
}

export function formatLocal(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString(undefined, {
    year: "numeric",
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}

/**
 * Time of day to the millisecond — `14:03:07.221`.
 *
 * Milliseconds are kept because the gap between two lines of a burst is the
 * thing being read, and at second resolution a whole batch collapses onto one
 * instant.
 */
export function formatClock(iso: string, local: boolean): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;

  const [h, m, s, ms] = local
    ? [
        date.getHours(),
        date.getMinutes(),
        date.getSeconds(),
        date.getMilliseconds(),
      ]
    : [
        date.getUTCHours(),
        date.getUTCMinutes(),
        date.getUTCSeconds(),
        date.getUTCMilliseconds(),
      ];

  const pad = (n: number, width = 2) => String(n).padStart(width, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}.${pad(ms, 3)}`;
}

/** `2026-08-12`, used to detect and label a day boundary. */
export function formatDay(iso: string, local: boolean): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;

  const pad = (n: number) => String(n).padStart(2, "0");
  return local
    ? `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
    : date.toISOString().slice(0, 10);
}

export function formatRelative(iso: string, now = Date.now()): string {
  const then = new Date(iso).getTime();
  if (Number.isNaN(then)) return iso;

  const seconds = Math.round((now - then) / 1000);
  const future = seconds < 0;
  const abs = Math.abs(seconds);

  const [value, unit]: [number, Intl.RelativeTimeFormatUnit] =
    abs < 60
      ? [abs, "second"]
      : abs < 3600
        ? [Math.round(abs / 60), "minute"]
        : abs < 86400
          ? [Math.round(abs / 3600), "hour"]
          : abs < 2592000
            ? [Math.round(abs / 86400), "day"]
            : [Math.round(abs / 2592000), "month"];

  return new Intl.RelativeTimeFormat(undefined, { numeric: "auto" }).format(
    future ? value : -value,
    unit,
  );
}

export function formatDuration(fromIso: string, toIso: string): string {
  const ms = new Date(toIso).getTime() - new Date(fromIso).getTime();
  if (Number.isNaN(ms) || ms < 0) return "—";
  if (ms < 1000) return `${ms}ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${seconds.toFixed(seconds < 10 ? 1 : 0)}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${Math.round(seconds % 60)}s`;
  return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

/**
 * A signed millisecond span, at the coarsest unit that still says something.
 *
 * The sign is kept: negative means the sender's clock is ahead of the
 * server's, which is a different fault from a slow network, and dropping it
 * would merge the two.
 */
export function formatLagMs(ms: number | null): string {
  if (ms === null) return "—";

  const sign = ms < 0 ? "−" : "";
  const abs = Math.abs(ms);

  if (abs < 1000) return `${sign}${Math.round(abs)}ms`;
  if (abs < 60_000) return `${sign}${(abs / 1000).toFixed(abs < 10_000 ? 2 : 1)}s`;
  if (abs < 3_600_000) return `${sign}${(abs / 60_000).toFixed(1)}m`;
  if (abs < 86_400_000) return `${sign}${(abs / 3_600_000).toFixed(1)}h`;
  return `${sign}${(abs / 86_400_000).toFixed(1)}d`;
}

export function formatCount(n: number): string {
  return new Intl.NumberFormat(undefined).format(n);
}

/** "1 field", "3 fields" — the `s` is not free. */
export function plural(n: number, singular: string, plural?: string): string {
  return `${formatCount(n)} ${n === 1 ? singular : (plural ?? `${singular}s`)}`;
}

/**
 * How a status is drawn.
 *
 * Colour is never the only signal — every use of these pairs the variant with
 * the status word itself, so the meaning survives for a reader who cannot
 * distinguish the two hues.
 */
export const STATUS_VARIANT: Record<
  EventStatus,
  "neutral" | "ink" | "success" | "danger"
> = {
  init: "ink",
  log: "neutral",
  success: "success",
  failure: "danger",
  // Neutral is the only honest variant. `finished` asserts nothing about how
  // the run went, so it must not borrow success's green or danger's red.
  finished: "neutral",
};

export const OUTCOME_VARIANT: Record<
  RunOutcome,
  "neutral" | "success" | "danger"
> = {
  succeeded: "success",
  failed: "danger",
  finished: "neutral",
  open: "neutral",
};

/**
 * `open` is not a synonym for running — the data cannot tell us which.
 *
 * `finished` says two things at once, and both matter: the run ended, and
 * nothing asserted whether it ended well. Reading it as either outcome would
 * put a claim in the reader's head that no event supports.
 */
export const OUTCOME_LABEL: Record<RunOutcome, string> = {
  succeeded: "succeeded",
  failed: "failed",
  finished: "ended, outcome unknown",
  open: "no terminal event",
};

export function firstLine(message: string): string {
  const index = message.indexOf("\n");
  return index === -1 ? message : message.slice(0, index);
}
