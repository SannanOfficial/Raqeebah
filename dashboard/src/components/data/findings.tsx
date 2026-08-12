import { CheckIcon, AlertTriangleIcon, MinusIcon } from "lucide-react";

import { Copyable } from "@/components/data/copyable";
import type { Finding } from "@/lib/api/types";
import { formatCount, shortHash } from "@/lib/format";

/**
 * What each finding means, in the reader's terms.
 *
 * A verification report is only useful if the person reading it can tell a
 * deleted row from an edited one, so each kind gets its own sentence rather
 * than a generic "integrity error".
 */
function describe(finding: Finding): { title: string; detail: string } {
  switch (finding.kind) {
    case "content_hash_mismatch":
      return {
        title: `Message altered at ${finding.sequence_number}`,
        detail:
          "The stored message no longer matches its content hash, so it was edited directly in the database rather than through the application.",
      };
    case "chain_hash_mismatch":
      return {
        title: `Chain broken at ${finding.sequence_number}`,
        detail:
          "This event's link does not follow from the one before it. Either it was altered, or an event ahead of it was.",
      };
    case "sequence_gap":
      return {
        title: `Events missing between ${finding.after} and ${finding.next}`,
        detail:
          "Sequence numbers skip. Records were removed from the middle of the chain.",
      };
    case "invalid_signature":
      return {
        title: `Signature invalid at ${finding.sequence_number}`,
        detail:
          "A stored signature does not verify against the public key, so it was not produced by this server's signing key.",
      };
    case "signature_head_mismatch":
      return {
        title: `Records changed after signing at ${finding.sequence_number}`,
        detail:
          "The signature is genuine, but the events no longer produce the head it attests to — they were altered after it was signed.",
      };
    case "truncated":
      return {
        title: `Chain truncated — ${formatCount(finding.checkpoint - finding.actual)} events missing from the end`,
        detail: `The local checkpoint records ${formatCount(finding.checkpoint)} events but the database holds ${formatCount(finding.actual)}. Records were removed from the end, which the chain alone cannot reveal.`,
      };
    case "unknown_signing_key":
      return {
        title: `Signed by an unknown key at ${finding.sequence_number}`,
        detail: `Signature ${finding.public_key_id} was not made by the key this server holds. Expected after a key rotation; otherwise it warrants investigation.`,
      };
  }
}

function hashes(finding: Finding): [string, string][] {
  if (
    finding.kind === "content_hash_mismatch" ||
    finding.kind === "chain_hash_mismatch"
  ) {
    return [
      ["expected", finding.expected],
      ["stored", finding.stored],
    ];
  }
  if (finding.kind === "signature_head_mismatch") {
    return [
      ["signed head", finding.signed_head],
      ["actual head", finding.actual_head],
    ];
  }
  return [];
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
            This chain holds no records yet. There is nothing here to be intact
            or broken.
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
          <p className="mt-0.5 text-sm text-muted-foreground">
            {checkedLabel} Every hash recomputes, every signature verifies, and
            nothing has been removed.
          </p>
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
          <p className="mt-0.5 text-sm text-muted-foreground">
            {checkedLabel} The records below do not match what was written.
          </p>
        </div>
      </div>

      <ol className="mt-4 border-l-2 border-danger pl-4">
        {findings.map((finding, index) => {
          const { title, detail } = describe(finding);
          return (
            <li key={index} className="relative pb-5 last:pb-0">
              <span
                aria-hidden
                className="absolute top-1.5 -left-[1.3125rem] size-2 bg-danger"
              />
              <p className="text-sm font-medium">{title}</p>
              <p className="mt-0.5 text-sm text-muted-foreground">{detail}</p>

              {hashes(finding).length > 0 ? (
                <dl className="mt-2 grid gap-1 text-xs sm:grid-cols-2">
                  {hashes(finding).map(([label, value]) => (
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
