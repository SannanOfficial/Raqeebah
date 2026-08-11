/**
 * Seed data for the console.
 *
 * Shaped after `crates/server/migrations/` — every event carries a `runId`,
 * `sequence_number`, a `status` from `init | success | failure | log`, a
 * message and a JSONB-style `metadata` bag.
 *
 * The console streams these through its `source` column and filters them by
 * message, which is the tsvector index made visible.
 *
 * Everything is fixed and deterministic. No Math.random, no Date.now — both
 * would desync server and client rendering.
 */

export const LANES = ["run", "sdk", "watch", "hook"] as const;
export type Lane = (typeof LANES)[number];

export type SeedEvent = {
  seq: number;
  runId: string;
  service: string;
  lane: Lane;
  status: "init" | "success" | "failure" | "log";
  /** Clock time as displayed. Presentational only. */
  time: string;
  message: string;
  metadata: Record<string, string | number>;
};

export const EVENTS: SeedEvent[] = [
  { seq: 1, runId: "run_8f2a", service: "billing-cron", lane: "run", status: "init", time: "02:00:00", message: "billing.nightly start", metadata: { host: "web-01", env: "prod" } },
  { seq: 2, runId: "run_8f2a", service: "billing-cron", lane: "run", status: "log", time: "02:00:01", message: "connected to postgres", metadata: { host: "web-01", env: "prod", pool: 10 } },
  { seq: 3, runId: "run_8f2a", service: "billing-cron", lane: "sdk", status: "log", time: "02:00:04", message: "loaded 4128 open invoices", metadata: { host: "web-01", env: "prod", count: 4128 } },
  { seq: 4, runId: "run_8f2a", service: "billing-cron", lane: "sdk", status: "log", time: "02:00:09", message: "charge batch 1 of 5 submitted", metadata: { host: "web-01", env: "prod", batch: 1 } },
  { seq: 5, runId: "run_8f2a", service: "billing-cron", lane: "sdk", status: "failure", time: "02:00:12", message: "payment declined card_expired", metadata: { host: "web-01", env: "prod", customer: "cus_41ba" } },
  { seq: 6, runId: "run_8f2a", service: "billing-cron", lane: "sdk", status: "log", time: "02:00:15", message: "charge batch 2 of 5 submitted", metadata: { host: "web-01", env: "prod", batch: 2 } },
  { seq: 7, runId: "run_8f2a", service: "billing-cron", lane: "run", status: "success", time: "02:00:31", message: "billing.nightly complete", metadata: { host: "web-01", env: "prod", charged: 4102 } },

  { seq: 8, runId: "run_c14d", service: "billing-cron", lane: "run", status: "init", time: "02:00:00", message: "billing.nightly start", metadata: { host: "web-02", env: "prod" } },
  { seq: 9, runId: "run_c14d", service: "billing-cron", lane: "run", status: "log", time: "02:00:01", message: "connected to postgres", metadata: { host: "web-02", env: "prod", pool: 10 } },
  { seq: 10, runId: "run_c14d", service: "billing-cron", lane: "sdk", status: "log", time: "02:00:05", message: "loaded 4131 open invoices", metadata: { host: "web-02", env: "prod", count: 4131 } },
  { seq: 11, runId: "run_c14d", service: "billing-cron", lane: "sdk", status: "log", time: "02:00:11", message: "charge batch 1 of 5 submitted", metadata: { host: "web-02", env: "prod", batch: 1 } },
  { seq: 12, runId: "run_c14d", service: "billing-cron", lane: "sdk", status: "failure", time: "02:00:19", message: "gateway timeout after 8000ms", metadata: { host: "web-02", env: "prod", gateway: "stripe" } },
  { seq: 13, runId: "run_c14d", service: "billing-cron", lane: "sdk", status: "failure", time: "02:00:27", message: "gateway timeout after 8000ms", metadata: { host: "web-02", env: "prod", gateway: "stripe" } },
  { seq: 14, runId: "run_c14d", service: "billing-cron", lane: "run", status: "failure", time: "02:00:35", message: "billing.nightly aborted", metadata: { host: "web-02", env: "prod", charged: 812 } },

  { seq: 15, runId: "run_2b70", service: "api", lane: "hook", status: "log", time: "09:14:02", message: "GET /v1/invoices 200", metadata: { host: "web-01", env: "prod", ms: 42 } },
  { seq: 16, runId: "run_2b70", service: "api", lane: "hook", status: "log", time: "09:14:03", message: "GET /v1/customers 200", metadata: { host: "web-01", env: "prod", ms: 31 } },
  { seq: 17, runId: "run_2b70", service: "api", lane: "hook", status: "failure", time: "09:14:06", message: "POST /v1/charges 502 upstream", metadata: { host: "web-01", env: "prod", ms: 8004 } },
  { seq: 18, runId: "run_2b70", service: "api", lane: "hook", status: "log", time: "09:14:07", message: "GET /v1/invoices 200", metadata: { host: "web-03", env: "prod", ms: 38 } },
  { seq: 19, runId: "run_2b70", service: "api", lane: "hook", status: "log", time: "09:14:09", message: "rate limit applied to key svc_9d", metadata: { host: "web-03", env: "prod", ms: 2 } },
  { seq: 20, runId: "run_2b70", service: "api", lane: "hook", status: "log", time: "09:14:12", message: "GET /v1/reports 200", metadata: { host: "web-03", env: "staging", ms: 96 } },

  { seq: 21, runId: "run_5e91", service: "ingest-worker", lane: "run", status: "init", time: "09:12:00", message: "worker.start pid=8812", metadata: { host: "job-01", env: "prod" } },
  { seq: 22, runId: "run_5e91", service: "ingest-worker", lane: "run", status: "log", time: "09:12:04", message: "fetched 412 rows from queue", metadata: { host: "job-01", env: "prod", rows: 412 } },
  { seq: 23, runId: "run_5e91", service: "ingest-worker", lane: "run", status: "log", time: "09:12:31", message: "fetched 388 rows from queue", metadata: { host: "job-01", env: "prod", rows: 388 } },
  { seq: 24, runId: "run_5e91", service: "ingest-worker", lane: "sdk", status: "failure", time: "09:13:02", message: "parse error on line 4471", metadata: { host: "job-01", env: "prod", file: "batch-77.ndjson" } },
  { seq: 25, runId: "run_5e91", service: "ingest-worker", lane: "run", status: "log", time: "09:13:40", message: "fetched 401 rows from queue", metadata: { host: "job-01", env: "prod", rows: 401 } },
  { seq: 26, runId: "run_5e91", service: "ingest-worker", lane: "run", status: "success", time: "09:14:11", message: "worker.exit status=0", metadata: { host: "job-01", env: "prod", rows: 1201 } },

  { seq: 27, runId: "run_a33c", service: "report-gen", lane: "watch", status: "log", time: "06:00:02", message: "report.csv changed +18 lines", metadata: { host: "job-02", env: "prod", file: "report.csv" } },
  { seq: 28, runId: "run_a33c", service: "report-gen", lane: "watch", status: "log", time: "06:00:44", message: "report.csv changed +204 lines", metadata: { host: "job-02", env: "prod", file: "report.csv" } },
  { seq: 29, runId: "run_a33c", service: "report-gen", lane: "watch", status: "log", time: "06:01:29", message: "audit.log changed +3 lines", metadata: { host: "job-02", env: "prod", file: "audit.log" } },
  { seq: 30, runId: "run_a33c", service: "report-gen", lane: "sdk", status: "success", time: "06:02:00", message: "report.monthly complete", metadata: { host: "job-02", env: "prod", rows: 20933 } },

  { seq: 31, runId: "run_71fd", service: "api", lane: "hook", status: "log", time: "11:02:10", message: "GET /v1/invoices 200", metadata: { host: "web-02", env: "staging", ms: 55 } },
  { seq: 32, runId: "run_71fd", service: "api", lane: "hook", status: "failure", time: "11:02:14", message: "payment declined insufficient_funds", metadata: { host: "web-02", env: "staging", customer: "cus_77de" } },
  { seq: 33, runId: "run_71fd", service: "api", lane: "sdk", status: "log", time: "11:02:20", message: "retry scheduled in 30s", metadata: { host: "web-02", env: "staging", attempt: 1 } },
  { seq: 34, runId: "run_71fd", service: "api", lane: "sdk", status: "success", time: "11:02:51", message: "charge captured on retry", metadata: { host: "web-02", env: "staging", attempt: 2 } },
  { seq: 35, runId: "run_9c04", service: "ingest-worker", lane: "watch", status: "log", time: "13:40:00", message: "inbox.txt changed +1 line", metadata: { host: "job-01", env: "prod", file: "inbox.txt" } },
  { seq: 36, runId: "run_9c04", service: "ingest-worker", lane: "run", status: "failure", time: "13:41:12", message: "worker.exit status=1", metadata: { host: "job-01", env: "prod", signal: "SIGTERM" } },
];
