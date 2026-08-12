"use server";

import { refresh } from "next/cache";

import { tombstoneEvent } from "@/lib/api/resources";

export interface ActionState {
  error?: string;
  ok?: boolean;
}

/**
 * Destroys an event's content, permanently.
 *
 * The server wipes the message and its salt while keeping the content hash, so
 * the chain still verifies and the event keeps its place — but the content
 * itself cannot be recovered, and without the salt it cannot even be confirmed
 * against a guess. That is what makes it an erasure rather than a hide.
 */
export async function tombstone(
  _previous: ActionState,
  formData: FormData,
): Promise<ActionState> {
  const eventId = String(formData.get("event_id") ?? "");
  const reason = String(formData.get("reason") ?? "").trim();

  if (!eventId) return { error: "Missing event." };
  if (!reason) {
    return {
      error:
        "A reason is required — it is the only record of why this content is gone.",
    };
  }

  const result = await tombstoneEvent(eventId, reason);

  if (!result.ok) {
    return { error: result.message };
  }

  // Nothing is cached server-side, so there is no cache to invalidate — the
  // RSC payload simply needs refetching so the row redraws as redacted.
  refresh();
  return { ok: true };
}
