"use client";

import { useState } from "react";

import type { RollupBucket } from "@/lib/api/types";
import { formatCount } from "@/lib/format";
import { Timestamp } from "@/components/data/timestamp";

/**
 * Event volume over time, with failures called out.
 *
 * An *emphasis* chart, not a categorical one: total volume is context and
 * failures are the point, so it is one hue plus a de-emphasis grey rather than
 * a stack of five status colours.
 *
 * That choice is forced, not stylistic. Stacking by status would put the
 * success green and the failure red adjacent, and those separate by only
 * ΔE 3.5 under deuteranopia — the two categories a reader most needs to tell
 * apart would be the two they cannot. Giving failures their own band encodes
 * them by position, which no colour vision deficiency affects.
 *
 * Rendered as inline SVG. One chart of this shape does not justify a charting
 * dependency, and hand-drawing it keeps the fills on the design tokens so both
 * themes follow automatically.
 *
 * Note the absence of `<title>` elements inside the SVG: React treats `<title>`
 * as hoistable document metadata, which produces a hydration mismatch when it
 * is used for its SVG meaning. The hover layer below replaces it, and is
 * better anyway — no browser tooltip delay.
 */
export function VolumeChart({
  buckets,
  className,
}: {
  buckets: RollupBucket[];
  className?: string;
}) {
  const [hovered, setHovered] = useState<number | null>(null);

  if (buckets.length === 0) {
    return (
      <p className="border border-dashed border-rule px-4 py-8 text-center text-sm text-muted-foreground">
        No activity in this window.
      </p>
    );
  }

  // Roll the per-status rows up into one column per hour.
  const byHour = new Map<string, { total: number; failures: number }>();
  for (const bucket of buckets) {
    const entry = byHour.get(bucket.bucket_hour) ?? { total: 0, failures: 0 };
    entry.total += bucket.event_count;
    if (bucket.status === "failure") entry.failures += bucket.event_count;
    byHour.set(bucket.bucket_hour, entry);
  }

  const columns = [...byHour.entries()]
    .map(([hour, counts]) => ({ hour, ...counts }))
    .sort((a, b) => a.hour.localeCompare(b.hour));

  const peak = Math.max(...columns.map((c) => c.total), 1);
  const totalEvents = columns.reduce((sum, c) => sum + c.total, 0);
  const totalFailures = columns.reduce((sum, c) => sum + c.failures, 0);

  const width = 100;
  const volumeHeight = 34;
  const failureHeight = 6;
  const gap = 3;
  const barWidth = width / columns.length;
  // A surface gap between adjacent fills, in viewBox units.
  const inset = Math.min(barWidth * 0.16, 0.5);

  const active = hovered === null ? null : columns[hovered];

  return (
    <figure className={className}>
      <div className="relative">
        <svg
          viewBox={`0 0 ${width} ${volumeHeight + gap + failureHeight}`}
          preserveAspectRatio="none"
          className="h-32 w-full"
          role="img"
          aria-label={`Event volume by hour. ${formatCount(totalEvents)} events across ${columns.length} hours, of which ${formatCount(totalFailures)} are failures. Peak ${formatCount(peak)} events in one hour.`}
          onMouseLeave={() => setHovered(null)}
        >
          {columns.map((column, i) => {
            const x = i * barWidth;
            const h = (column.total / peak) * volumeHeight;
            const isActive = hovered === i;

            return (
              <g key={column.hour}>
                <rect
                  x={x + inset}
                  y={volumeHeight - h}
                  width={Math.max(barWidth - inset * 2, 0.4)}
                  height={h}
                  className={
                    isActive ? "fill-ink" : "fill-chart-volume"
                  }
                />

                {column.failures > 0 ? (
                  <rect
                    x={x + inset}
                    y={volumeHeight + gap}
                    width={Math.max(barWidth - inset * 2, 0.4)}
                    height={failureHeight}
                    className="fill-danger"
                  />
                ) : null}

                {/* A full-height hit target, so the pointer catches short bars
                    and empty hours as readily as tall ones. */}
                <rect
                  x={x}
                  y={0}
                  width={barWidth}
                  height={volumeHeight + gap + failureHeight}
                  fill="transparent"
                  onMouseEnter={() => setHovered(i)}
                />
              </g>
            );
          })}

          <line
            x1="0"
            y1={volumeHeight}
            x2={width}
            y2={volumeHeight}
            className="stroke-rule"
            strokeWidth="0.3"
            vectorEffect="non-scaling-stroke"
          />
        </svg>

        {active ? (
          <div
            role="status"
            className="pointer-events-none absolute top-0 right-0 border border-rule bg-paper px-2 py-1 text-xs"
          >
            <Timestamp value={active.hour} className="text-[0.6875rem]" />
            <span className="mt-0.5 block">
              {formatCount(active.total)} events
              {active.failures > 0 ? (
                <span className="text-danger">
                  {" · "}
                  {formatCount(active.failures)} failed
                </span>
              ) : null}
            </span>
          </div>
        ) : null}
      </div>

      {/* A legend, because there are two series — identity is never carried by
          colour alone. */}
      <figcaption className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
        <span className="flex items-center gap-1.5">
          <span aria-hidden className="inline-block h-2 w-3 bg-chart-volume" />
          {formatCount(totalEvents)} events
        </span>
        <span className="flex items-center gap-1.5">
          <span aria-hidden className="inline-block h-2 w-3 bg-danger" />
          {formatCount(totalFailures)}{" "}
          {totalFailures === 1 ? "failure" : "failures"}
        </span>
        <span className="rq-data ml-auto">peak {formatCount(peak)}/hour</span>
      </figcaption>
    </figure>
  );
}
