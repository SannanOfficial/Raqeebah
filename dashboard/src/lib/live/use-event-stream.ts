"use client";

import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";

import type { EventRecord } from "@/lib/api/types";

export type StreamStatus = "connecting" | "open" | "closed";

/** Why the caller has to go back to the server rather than trust the stream. */
export type DesyncReason = "lagged" | "reconnected";

export type DeniedReason = "unauthenticated" | "forbidden";

export interface EventStreamOptions {
  projectId: string;
  /** Narrowing. Supplying either asks the server for whole records. */
  serviceId?: string;
  runId?: string;

  onRecords?: (records: EventRecord[]) => void;
  onTally?: (count: number) => void;
  onDesync?: (reason: DesyncReason) => void;
  onDenied?: (reason: DeniedReason) => void;

  enabled?: boolean;
}

const BACKOFF_MS = [5_000, 10_000, 20_000, 40_000, 60_000];

function parse<T>(raw: string): T | null {
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

/**
 * One live connection, for as long as the caller wants it.
 *
 * `EventSource` reconnects itself after a network error, but a non-200 is
 * terminal for it — which is exactly right for a refusal and exactly wrong
 * while the server is restarting, since that answers 502 through the proxy.
 * So the retry for that case is here, and a refusal is left dead.
 */
export function useEventStream({
  projectId,
  serviceId,
  runId,
  onRecords,
  onTally,
  onDesync,
  onDenied,
  enabled = true,
}: EventStreamOptions): StreamStatus {
  const [status, setStatus] = useState<StreamStatus>("connecting");
  const [attempt, setAttempt] = useState(0);

  /**
   * Every callback goes through `useEffectEvent`.
   *
   * Callers pass inline arrows, so without this the effect's dependencies
   * would change on every parent render and the connection would be torn down
   * and rebuilt each time — a reconnect loop that also burns a subscriber seat
   * per cycle.
   */
  const handleRecords = useEffectEvent((records: EventRecord[]) => {
    onRecords?.(records);
  });
  const handleTally = useEffectEvent((count: number) => {
    onTally?.(count);
  });
  const handleDesync = useEffectEvent((reason: DesyncReason) => {
    onDesync?.(reason);
  });
  const handleDenied = useEffectEvent((reason: DeniedReason) => {
    onDenied?.(reason);
  });

  const url = useMemo(() => {
    const params = new URLSearchParams({ project_id: projectId });
    if (serviceId) params.set("service_id", serviceId);
    if (runId) params.set("run_id", runId);
    return `/api/stream?${params}`;
  }, [projectId, serviceId, runId]);

  /** Set by a `denied` frame. The connection stays dead until the page does. */
  const refused = useRef(false);
  /** Distinguishes the first connection from a reconnection. */
  const everOpened = useRef(false);
  const retryTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!enabled) return;

    refused.current = false;
    const source = new EventSource(url);

    source.addEventListener("open", () => {
      setStatus("open");
      if (everOpened.current) handleDesync("reconnected");
      everOpened.current = true;
    });

    source.addEventListener("records", (event) => {
      const payload = parse<{ records: EventRecord[] }>(event.data);
      if (payload?.records?.length) handleRecords(payload.records);
    });

    source.addEventListener("tally", (event) => {
      const payload = parse<{ count: number }>(event.data);
      handleTally(payload?.count ?? 0);
    });

    source.addEventListener("run_started", () => handleTally(0));
    source.addEventListener("service_registered", () => handleTally(0));

    source.addEventListener("lagged", () => handleDesync("lagged"));

    source.addEventListener("denied", (event) => {
      const payload = parse<{ reason: DeniedReason }>(event.data);
      refused.current = true;
      source.close();
      setStatus("closed");
      handleDenied(payload?.reason ?? "unauthenticated");
    });

    source.onerror = () => {
      if (source.readyState !== EventSource.CLOSED) {
        setStatus("connecting");
        return;
      }

      setStatus("closed");
      if (refused.current) return;

      const wait = BACKOFF_MS[Math.min(attempt, BACKOFF_MS.length - 1)];
      retryTimer.current = setTimeout(() => {
        setStatus("connecting");
        setAttempt((n) => n + 1);
      }, wait);
    };

    return () => {
      source.close();
      if (retryTimer.current) clearTimeout(retryTimer.current);
    };
  }, [url, enabled, attempt]);

  // Derived rather than written on the way in — a disabled stream is closed
  // by definition, and writing that from the effect body is the cascading
  // render the lint rule exists to stop.
  return enabled ? status : "closed";
}
