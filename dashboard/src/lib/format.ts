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
};

export const OUTCOME_VARIANT: Record<
  RunOutcome,
  "neutral" | "success" | "danger"
> = {
  succeeded: "success",
  failed: "danger",
  open: "neutral",
};

/** `open` is not a synonym for running — the data cannot tell us which. */
export const OUTCOME_LABEL: Record<RunOutcome, string> = {
  succeeded: "succeeded",
  failed: "failed",
  open: "no terminal event",
};

export function firstLine(message: string): string {
  const index = message.indexOf("\n");
  return index === -1 ? message : message.slice(0, index);
}
