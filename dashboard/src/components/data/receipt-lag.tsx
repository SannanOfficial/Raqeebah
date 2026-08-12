import { cn } from "@/lib/utils";
import { formatCount, formatLagMs, plural } from "@/lib/format";
import type { ReceiptLag, ServiceLag } from "@/lib/api/types";

/**
 * How far behind its own claimed timestamp each event arrived.
 *
 * Read off the hourly rollups, never off `events` — the average over the raw
 * table is a full scan, and this view is meant to open instantly on a register
 * with a billion rows in it.
 *
 * Bucketed by receipt time rather than sender time. On the sender axis an
 * event is filed under when the client *claims* it happened, so a client whose
 * clock is three months out files its lag three months outside the window and
 * becomes invisible — which is precisely the client this panel exists to find.
 */
export function ReceiptLagPanel({
  lag,
  services,
  className,
}: {
  lag: ReceiptLag;
  services: ServiceLag[];
  className?: string;
}) {
  if (lag.event_count === 0) {
    return (
      <div className={cn("border border-rule p-3", className)}>
        <p className="text-sm text-muted-foreground">
          No events received in this window.
        </p>
      </div>
    );
  }

  // Only the services that actually move the mean. A list of every service at
  // 40ms is noise around the one at four hours.
  const worst = services
    .filter((service) => service.max_ms !== null)
    .slice(0, 5);

  return (
    <div className={cn("border border-rule", className)}>
      <div className="grid gap-px bg-rule sm:grid-cols-3">
        <Stat label="Mean" value={formatLagMs(lag.mean_ms)} emphasis />
        <Stat label="Fastest" value={formatLagMs(lag.min_ms)} />
        <Stat label="Slowest" value={formatLagMs(lag.max_ms)} />
      </div>

      <p className="border-t border-rule px-3 py-2 text-xs text-muted-foreground">
        Over {plural(lag.event_count, "event")}. Negative means the sender was
        ahead of the server.
      </p>

      {worst.length > 0 ? (
        <table className="w-full border-t border-rule text-xs">
          <thead>
            <tr className="border-b border-rule">
              <th className="rq-label px-3 py-1.5 text-left text-[0.625rem] font-normal text-muted-foreground">
                Service
              </th>
              <th className="rq-label px-3 py-1.5 text-right text-[0.625rem] font-normal text-muted-foreground">
                Events
              </th>
              <th className="rq-label px-3 py-1.5 text-right text-[0.625rem] font-normal text-muted-foreground">
                Mean
              </th>
              <th className="rq-label px-3 py-1.5 text-right text-[0.625rem] font-normal text-muted-foreground">
                Slowest
              </th>
            </tr>
          </thead>
          <tbody>
            {worst.map((service) => (
              <tr
                key={service.service_id}
                className="border-b border-rule last:border-b-0"
              >
                <td className="max-w-0 truncate px-3 py-1.5">
                  {service.process_name}
                </td>
                <td className="rq-data px-3 py-1.5 text-right text-muted-foreground">
                  {formatCount(service.event_count)}
                </td>
                <td className="rq-data px-3 py-1.5 text-right">
                  {formatLagMs(service.mean_ms)}
                </td>
                <td className="rq-data px-3 py-1.5 text-right">
                  {formatLagMs(service.max_ms)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}
    </div>
  );
}

function Stat({
  label,
  value,
  emphasis = false,
}: {
  label: string;
  value: string;
  emphasis?: boolean;
}) {
  return (
    <div className="bg-paper px-3 py-2.5">
      <p className="rq-label text-[0.625rem] text-muted-foreground">{label}</p>
      <p
        className={cn(
          "rq-data mt-0.5 tabular-nums",
          emphasis ? "text-xl" : "text-base text-muted-foreground",
        )}
      >
        {value}
      </p>
    </div>
  );
}
