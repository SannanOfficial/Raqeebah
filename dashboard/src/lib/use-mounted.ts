"use client";

import { useSyncExternalStore } from "react";

// A store that answers "has this hydrated yet". Nothing ever changes, so
// subscribe is a no-op; the value differs only between the two snapshots.
const noopSubscribe = () => () => {};
const clientSnapshot = () => true;
const serverSnapshot = () => false;

/**
 * False on the server and on the first client render, true afterwards.
 *
 * The gate for anything that depends on the reader's machine — timezone,
 * locale, clock. Formatting those on the first client render instead would
 * produce markup that differs from the server's, and React would discard the
 * tree.
 */
export function useMounted(): boolean {
  return useSyncExternalStore(noopSubscribe, clientSnapshot, serverSnapshot);
}
