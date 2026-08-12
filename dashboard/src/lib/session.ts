import "server-only";

import { cache } from "react";

import { getIdentity } from "@/lib/api/resources";
import type { Identity, Role } from "@/lib/api/types";

/**
 * The current user, fetched once per request.
 *
 * React's `cache` dedupes this across every component in a single render, so a
 * layout, a page and three children asking who is signed in produce one call
 * rather than five. It does not persist between requests, which is the point —
 * a role change must take effect on the next navigation, not thirty days later.
 */
export const currentUser = cache(async (): Promise<Identity> => getIdentity());

const RANK: Record<Role, number> = { viewer: 0, admin: 1, superadmin: 2 };

export function atLeast(role: Role, minimum: Role): boolean {
  return RANK[role] >= RANK[minimum];
}

/**
 * Whether the UI should offer an action.
 *
 * These mirror the server's permission table, and they exist only to decide
 * what to render. The server re-checks every one of them and is the actual
 * boundary — a UI that hides a button has not prevented anything.
 */
export const can = {
  createProject: (role: Role) => atLeast(role, "admin"),
  manageUsers: (role: Role) => atLeast(role, "admin"),
  manageApiKeys: (role: Role) => atLeast(role, "admin"),
  revokeService: (role: Role) => atLeast(role, "admin"),
  readAuditLog: (role: Role) => atLeast(role, "admin"),
  tombstoneEvent: (role: Role) => role === "superadmin",
};
