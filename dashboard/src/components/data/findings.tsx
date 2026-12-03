import { CheckIcon, AlertTriangleIcon, MinusIcon } from "lucide-react";

import { Copyable } from "@/components/data/copyable";
import type { Finding } from "@/lib/api/types";
import { formatCount, shortHash } from "@/lib/format";

/** The one-line headline for each kind, with the numbers that identify it. */
function title(finding: Finding): string {
  switch (finding.kind) {
    case "content_hash_mismatch":
      return `Message altered at ${finding.sequence_number}`;
    case "chain_hash_mismatch":
      return `Chain broken at ${finding.sequence_number}`;
    case "sequence_gap":
      return `Events missing between ${finding.after} and ${finding.next}`;
    case "invalid_signature":
      return `Signature invalid at ${finding.sequence_number}`;
    case "signature_head_mismatch":
      return `Records changed after signing at ${finding.sequence_number}`;
    case "truncated":
      return `Chain truncated — ${formatCount(finding.checkpoint - finding.actual)} events missing from the end`;
    case "unknown_signing_key":
      return `Signed by an unknown key at ${finding.sequence_number}`;
    case "missing_post_quantum_signature":
      return `No post-quantum signature at ${finding.sequence_number}`;
    case "invalid_post_quantum_signature":
      return `Post-quantum signature invalid at ${finding.sequence_number}`;
  }
}

/**
 * The values behind a finding, as fields rather than sentences.
 *
 * `truncated` and `unknown_signing_key` carry numbers that appear nowhere else,
 * so they are listed here rather than lost with the prose.
 */
function fields(finding: Finding): [string, string][] {
  switch (finding.kind) {
    case "content_hash_mismatch":
    case "chain_hash_mismatch":
      return [
        ["expected", finding.expected],
        ["stored", finding.stored],
      ];
    case "signature_head_mismatch":
      return [
        ["signed head", finding.signed_head],
        ["actual head", finding.actual_head],
      ];
    case "truncated":
      return [
        ["checkpoint", formatCount(finding.checkpoint)],
        ["stored", formatCount(finding.actual)],
      ];
    case "unknown_signing_key":
      return [["public key id", finding.public_key_id]];
    default:
      return [];
  }
}

/**
 * Findings against a vertical rule that stops where the chain does.
 *
 * The rule is the one piece of the website's poster language carried over
 * literally, because here it is not decoration: an unbroken flood line means
 * the chain held, and it visibly stops at the first divergence.
 */
export function FindingsList({
  findings,
  verified,
  checkedLabel,
  recordsChecked,
}: {
  findings: Finding[];
  verified: boolean;
  checkedLabel: string;
  /** How many records the chain actually contains. */
  recordsChecked: number;
}) {
  // An empty chain verifies trivially, and reporting that as "chain intact,
  // nothing has been removed" would be a vacuous truth dressed as an
  // assurance. On a tool whose entire claim is the accuracy of its record,
  // that is the one sentence that must not appear.
  if (recordsChecked === 0) {
    return (
      <div className="flex items-start gap-3 border-l-2 border-rule bg-surface px-4 py-3">
        <MinusIcon
          className="mt-0.5 size-4 shrink-0 text-muted-foreground"
          aria-hidden
        />
        <div>
          <p className="text-sm font-medium">Nothing to verify</p>
          <p className="mt-0.5 text-sm text-muted-foreground">
            No records yet.
          </p>
        </div>
      </div>
    );
  }

  if (verified) {
    return (
      <div className="flex items-start gap-3 border-l-2 border-success bg-surface px-4 py-3">
        <CheckIcon className="mt-0.5 size-4 shrink-0 text-success" aria-hidden />
        <div>
          <p className="text-sm font-medium text-success">Chain intact</p>
          <p className="mt-0.5 text-sm text-muted-foreground">{checkedLabel}</p>
        </div>
      </div>
    );
  }

  return (
    <div>
      <div className="flex items-start gap-3 border-l-2 border-danger bg-surface px-4 py-3">
        <AlertTriangleIcon
          className="mt-0.5 size-4 shrink-0 text-danger"
          aria-hidden
        />
        <div>
          <p className="text-sm font-medium text-danger">
            {findings.length}{" "}
            {findings.length === 1 ? "discrepancy" : "discrepancies"} found
          </p>
          <p className="mt-0.5 text-sm text-muted-foreground">{checkedLabel}</p>
        </div>
      </div>

      <ol className="mt-4 border-l-2 border-danger pl-4">
        {findings.map((finding, index) => {
          const values = fields(finding);
          return (
            <li key={index} className="relative pb-5 last:pb-0">
              <span
                aria-hidden
                className="absolute top-1.5 -left-[1.3125rem] size-2 bg-danger"
              />
              <p className="text-sm font-medium">{title(finding)}</p>

              {values.length > 0 ? (
                <dl className="mt-2 grid gap-1 text-xs sm:grid-cols-2">
                  {values.map(([label, value]) => (
                    <div key={label} className="min-w-0">
                      <dt className="rq-label text-[0.5625rem] text-muted-foreground">
                        {label}
                      </dt>
                      <dd className="min-w-0">
                        <Copyable
                          value={value}
                          display={shortHash(value, 24)}
                          label={label}
                          className="text-xs text-muted-foreground"
                        />
                      </dd>
                    </div>
                  ))}
                </dl>
              ) : null}

              <p className="rq-label mt-1.5 text-[0.5625rem] text-muted-foreground">
                {finding.kind}
              </p>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
