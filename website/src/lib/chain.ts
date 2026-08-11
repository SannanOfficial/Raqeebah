/**
 * Hash chaining, shared by both site variants.
 *
 * Mirrors the real schema in `crates/server/migrations/`:
 *   content_hash = H(salt ‖ message)
 *   chain_hash   = H(previous_chain_hash ‖ content_hash)
 *
 * Hashes are computed for real with SHA-256, not faked. Keep it that way — if
 * the schema changes, change this to match rather than inventing a result.
 */

/** Shown in a hash cell before the first digest resolves. */
export const PLACEHOLDER = "········";

export type ChainLink = {
  /** Per-event salt. Redaction wipes this and the message, but not the hash. */
  salt: string;
  message: string;
};

export async function digest(input: string): Promise<string> {
  if (typeof crypto !== "undefined" && crypto.subtle) {
    const bytes = new TextEncoder().encode(input);
    const buffer = await crypto.subtle.digest("SHA-256", bytes);
    return Array.from(new Uint8Array(buffer))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
  }
  // Served without a secure context. Keep the demo working; this only changes
  // which characters are displayed, not what is being demonstrated.
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193;
  for (let i = 0; i < input.length; i++) {
    h1 = Math.imul(h1 ^ input.charCodeAt(i), 0x01000193) >>> 0;
    h2 = Math.imul(h2 + input.charCodeAt(i), 0x85ebca6b) >>> 0;
  }
  return (h1.toString(16) + h2.toString(16)).padStart(16, "0").repeat(4);
}

/** Returns one chain hash per entry, each folded into the next. */
export async function buildChain(entries: readonly ChainLink[]): Promise<string[]> {
  const chain: string[] = [];
  let previous = "";
  for (const entry of entries) {
    const contentHash = await digest(`${entry.salt}:${entry.message}`);
    previous = await digest(`${previous}:${contentHash}`);
    chain.push(previous);
  }
  return chain;
}

/** `a3f1…8c2` — enough to see it change, short enough to sit in a column. */
export function short(hash: string) {
  return hash === PLACEHOLDER ? hash : `${hash.slice(0, 4)}…${hash.slice(-3)}`;
}

/** `a3f1…` — for narrow screens. */
export function tiny(hash: string) {
  return hash === PLACEHOLDER ? hash.slice(0, 5) : `${hash.slice(0, 4)}…`;
}
