/**
 * Beyond four the panels are too narrow to read a stack trace in, and it
 * bounds what the page fetches before it paints.
 */
export const MAX_PANELS = 4;

/** Small enough that four of them paint quickly; scrolling up fills the rest. */
export const PANEL_LIMIT = 200;

/**
 * A run is identified by the pair, never the id alone.
 *
 * Run ids are only unique per service — the runs table keys its rows on
 * `${service_id}-${run_id}` for that reason — and the events query filters
 * `run_id` across the whole project. Two services that both name a run
 * `nightly` would otherwise collapse into one panel holding both.
 */
export function encodeRunKey(serviceId: string, runId: string): string {
  return `${serviceId}:${runId}`;
}

export function decodeRunKey(
  key: string,
): { serviceId: string; runId: string } | null {
  const split = key.indexOf(":");
  if (split <= 0 || split === key.length - 1) return null;
  return {
    serviceId: key.slice(0, split),
    runId: key.slice(split + 1),
  };
}
