/**
 * The wire format of the Raqeebah server, mirrored by hand.
 *
 * Source of truth is `crates/server/src/routes/*.rs` and `verify.rs`. These
 * are hand-maintained because there is no schema export yet; if the two drift,
 * the Rust struct wins. Generating them from the Rust structs with `ts-rs`
 * would remove that risk and is worth doing once the shape settles.
 *
 * Every timestamp is an RFC 3339 string, not a Date — JSON has no date type,
 * and parsing at the boundary would hide which fields are actually strings.
 */

export type Role = "viewer" | "admin" | "superadmin";

export const ROLES: readonly Role[] = ["viewer", "admin", "superadmin"];

/**
 * `init`, `success`, `failure` and `finished` are lifecycle transitions, at
 * most one of each per run. `log` is unbounded content.
 *
 * `finished` means the sender saw the run end but could not judge how. The CLI
 * wrapper reports it for any non-zero exit code, because plenty of programs
 * exit non-zero without failing — grep finding nothing, diff finding a
 * difference. Calling those failures would be an assertion the sender cannot
 * support.
 */
export type EventStatus = "init" | "success" | "failure" | "finished" | "log";

export const EVENT_STATUSES: readonly EventStatus[] = [
  "init",
  "log",
  "success",
  "failure",
  "finished",
];

/**
 * Which column a search term is matched against.
 *
 * Selected fields are ORed, so one term can find an event by its message or by
 * its id without the reader having to know which they are holding.
 */
export type SearchField = "message" | "metadata" | "run_id" | "id";

export const SEARCH_FIELDS: readonly SearchField[] = [
  "message",
  "metadata",
  "run_id",
  "id",
];

/**
 * How a term is matched.
 *
 * Only `message` has a tsvector behind it, so this means something different
 * per field: whole-word-or-prefix on the message, exact-vs-contains on a run
 * id, exact-vs-prefix on an event id, and nothing at all on metadata.
 */
export type MatchMode = "words" | "substring";

/**
 * `open` means no terminal event has arrived. That may mean still running,
 * abandoned, or a long-lived process that never terminates — the data cannot
 * distinguish them, so neither should the UI.
 *
 * `finished` is the narrower case `open` used to swallow: a terminal event did
 * arrive, and it declined to call the run a success or a failure.
 */
export type RunOutcome = "succeeded" | "failed" | "finished" | "open";

export const RUN_OUTCOMES: readonly RunOutcome[] = [
  "succeeded",
  "failed",
  "finished",
  "open",
];

/**
 * Which timestamp to filter and order by.
 *
 * `sender` is what the client claimed; `received` is when the server got it.
 * Neither is evidentiary — the sender's clock is untrusted, and receipt time
 * only bounds when the server learned of the event. Sequence and chain are
 * what carry weight.
 */
export type TimeSource = "sender" | "received";

export interface ProjectRecord {
  id: string;
  name: string;
  created_at: string;
  service_count: number;
}

export interface Identity {
  id: string;
  email: string;
  role: Role;
}

export interface LoginResponse {
  email: string;
  role: Role;
  expires_at: string;
}

export interface ServiceRecord {
  id: string;
  process_name: string;
  revoked: boolean;
  created_at: string;
  /** Whether anything was ever recorded under it. Deletion is refused if so. */
  has_events: boolean;
}

export interface RegisterServiceResponse {
  service_id: string;
  project_id: string;
  /** Shown once. Only its hash is stored, so it cannot be recovered. */
  api_key: string;
  warning: string;
}

export interface RevokeServiceResponse {
  service_id: string;
  process_name: string;
  revoked: boolean;
}

export interface EventRecord {
  id: string;
  service_id: string;
  run_id: string;
  sequence_number: number;
  status: EventStatus;
  /**
   * Null for two different reasons, and conflating them misrepresents the
   * record: lifecycle events legitimately carry no message, and a tombstoned
   * event has had its content destroyed. `tombstoned` is the only signal for
   * the second.
   */
  message: string | null;
  line_count: number;
  metadata: Record<string, unknown>;
  timestamp: string;
  created_at: string;
  tombstoned: boolean;
}

export interface EventPage {
  events: EventRecord[];
  /** Opaque `<micros>_<uuid>`. Keyset and forward-only. */
  next_cursor: string | null;
}

export interface RunRecord {
  run_id: string;
  service_id: string;
  outcome: RunOutcome;
  event_count: number;
  log_count: number;
  /** The `init` event's time. Null for runs that never emitted one. */
  started_at: string | null;
  first_event_at: string;
  last_event_at: string;
}

export interface RunPage {
  runs: RunRecord[];
  next_cursor: string | null;
}

export interface UserRecord {
  id: string;
  email: string;
  role: Role;
  created_at: string;
}

export interface AuditRecord {
  sequence_number: number;
  /** Null for actions taken from the host CLI, which has no account. */
  actor_email: string | null;
  action: string;
  target_id: string;
  details: Record<string, unknown>;
  timestamp: string;
}

export interface AuditPage {
  entries: AuditRecord[];
  next_cursor: number | null;
}

export interface RollupBucket {
  bucket_hour: string;
  status: EventStatus;
  event_count: number;
}

/**
 * The gap between the sender's claimed time and the moment the server recorded
 * the event, in milliseconds. Signed: negative means the sender's clock runs
 * ahead of the server's.
 *
 * This is not clock skew on its own. It also contains network time and any
 * batching the sender does, so an SDK that buffers for ten seconds reports ten
 * seconds with a perfect clock. Every field is null when the window holds no
 * events.
 */
export interface ReceiptLag {
  event_count: number;
  mean_ms: number | null;
  min_ms: number | null;
  max_ms: number | null;
}

export interface ServiceLag {
  service_id: string;
  process_name: string;
  event_count: number;
  mean_ms: number | null;
  max_ms: number | null;
}

export interface AnalyticsResponse {
  buckets: RollupBucket[];
  lag: ReceiptLag;
  /** Worst first, by absolute maximum. */
  service_lag: ServiceLag[];
  from: string;
  to: string | null;
  bucket_source: TimeSource;
}

export interface TombstoneResponse {
  event_id: string;
  sequence_number: number;
  audit_sequence_number: number;
}

/**
 * What verification found. Serde tags this with `kind`, so it is a
 * discriminated union rather than a bag of optional fields.
 */
export type Finding =
  | {
      kind: "content_hash_mismatch";
      sequence_number: number;
      expected: string;
      stored: string;
    }
  | {
      kind: "chain_hash_mismatch";
      sequence_number: number;
      expected: string;
      stored: string;
    }
  | { kind: "sequence_gap"; after: number; next: number }
  | { kind: "invalid_signature"; sequence_number: number }
  | {
      kind: "signature_head_mismatch";
      sequence_number: number;
      signed_head: string;
      actual_head: string;
    }
  | { kind: "truncated"; checkpoint: number; actual: number }
  | {
      kind: "unknown_signing_key";
      sequence_number: number;
      public_key_id: string;
    }
  | { kind: "missing_post_quantum_signature"; sequence_number: number }
  | { kind: "invalid_post_quantum_signature"; sequence_number: number };

export interface VerificationReport {
  service_id: string;
  events_checked: number;
  signatures_checked: number;
  findings: Finding[];
  verified: boolean;
}

export interface AuditVerificationReport {
  entries_checked: number;
  signatures_checked: number;
  findings: Finding[];
  verified: boolean;
}

export interface OkResponse {
  ok: boolean;
  sessions_ended?: number;
}

/**
 * What the server can actually do.
 *
 * Similarity search depends on pgvector being installed and an embedding model
 * being configured, and neither is knowable from the client. Without this the
 * only way to find out is to offer the control and let it fail.
 */
export interface Capabilities {
  trigram: boolean;
  vector: boolean;
  events_append_only: boolean;
  audit_append_only: boolean;
}

/**
 * One similarity result.
 *
 * `distance` is cosine distance — 0 is identical, 2 is opposite. It is not a
 * confidence and must never be drawn as one.
 */
export interface SimilarMatch extends EventRecord {
  distance: number;
}

/**
 * What was searched, and what was not.
 *
 * `eligible` counts events that carry a message and arrived after the feature
 * was switched on — the set coverage is guaranteed over. It replaced a count of
 * *every* event, which made a healthy server look 0.004% covered and would have
 * hidden a genuine gap inside the events that were never eligible anyway.
 *
 * `embedded === eligible` with nothing pending is the complete-coverage case,
 * and it is the ordinary one.
 */
export interface SimilarResponse {
  matches: SimilarMatch[];
  eligible: number;
  embedded: number;
  /** Queued, not yet embedded. Coverage is eventual; this is the lag. */
  pending: number;
  /** Set aside after repeated failures — genuinely not searchable. */
  quarantined: number;
}
