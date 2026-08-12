"use server";

import { refresh } from "next/cache";

import { MIN_PASSWORD_LENGTH } from "@/lib/constants";
import {
  addMembership,
  createUser,
  deleteUser,
  removeMembership,
  revokeUserSessions,
  updateUserRole,
} from "@/lib/api/resources";

export interface UserActionState {
  error?: string;
  ok?: boolean;
  message?: string;
}

export async function create(
  _previous: UserActionState,
  formData: FormData,
): Promise<UserActionState> {
  const email = String(formData.get("email") ?? "").trim();
  const password = String(formData.get("password") ?? "");
  const role = String(formData.get("role") ?? "viewer");

  if (!email.includes("@")) return { error: "Enter a valid email address." };
  if (password.length < MIN_PASSWORD_LENGTH) {
    return {
      error: `The password must be at least ${MIN_PASSWORD_LENGTH} characters.`,
    };
  }

  const result = await createUser(email, password, role);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true };
}

/**
 * Changes a role.
 *
 * The server ends every session the target holds, so the change takes effect
 * on their next request rather than whenever their session would have expired.
 * Saying so in the confirmation is the difference between a surprise and a
 * expected sign-out.
 */
export async function changeRole(
  _previous: UserActionState,
  formData: FormData,
): Promise<UserActionState> {
  const userId = String(formData.get("user_id") ?? "");
  const role = String(formData.get("role") ?? "");

  if (!userId || !role) return { error: "Missing user or role." };

  const result = await updateUserRole(userId, role);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true, message: "Role changed. Their sessions were ended." };
}

export async function remove(
  _previous: UserActionState,
  formData: FormData,
): Promise<UserActionState> {
  const userId = String(formData.get("user_id") ?? "");
  if (!userId) return { error: "Missing user." };

  const result = await deleteUser(userId);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true };
}

export async function endSessions(
  _previous: UserActionState,
  formData: FormData,
): Promise<UserActionState> {
  const userId = String(formData.get("user_id") ?? "");
  if (!userId) return { error: "Missing user." };

  const result = await revokeUserSessions(userId);
  if (!result.ok) return { error: result.message };

  refresh();
  return {
    ok: true,
    message: `${result.data.sessions_ended} session${result.data.sessions_ended === 1 ? "" : "s"} ended.`,
  };
}

export async function grantProject(
  _previous: UserActionState,
  formData: FormData,
): Promise<UserActionState> {
  const userId = String(formData.get("user_id") ?? "");
  const projectId = String(formData.get("project_id") ?? "");
  if (!userId || !projectId) return { error: "Missing user or project." };

  const result = await addMembership(userId, projectId);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true };
}

export async function revokeProject(
  _previous: UserActionState,
  formData: FormData,
): Promise<UserActionState> {
  const userId = String(formData.get("user_id") ?? "");
  const projectId = String(formData.get("project_id") ?? "");
  if (!userId || !projectId) return { error: "Missing user or project." };

  const result = await removeMembership(userId, projectId);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true };
}
