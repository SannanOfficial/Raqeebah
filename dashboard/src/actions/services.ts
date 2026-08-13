"use server";

import { refresh } from "next/cache";

import {
  deleteService,
  registerService,
  revokeService,
} from "@/lib/api/resources";

export interface RegisterState {
  error?: string;
  /**
   * Returned to the client exactly once, on the response to the action that
   * created it. The server stores only a hash, so this is the only moment the
   * key exists anywhere it can be read.
   */
  apiKey?: string;
  serviceId?: string;
  /**
   * Both names, because the CLI looks a service up by the pair. Events carry
   * neither — a service is identified on the wire by its id alone — so a name
   * mistyped at setup time is invisible afterwards. Handing back exactly what
   * the server recorded is what makes the setup command copyable rather than
   * transcribed.
   */
  projectName?: string;
  processName?: string;
}

export async function register(
  _previous: RegisterState,
  formData: FormData,
): Promise<RegisterState> {
  const projectName = String(formData.get("project_name") ?? "").trim();
  const processName = String(formData.get("process_name") ?? "").trim();

  if (!projectName || !processName) {
    return { error: "Both a project and a process name are required." };
  }

  const result = await registerService(projectName, processName);
  if (!result.ok) return { error: result.message };

  refresh();

  return {
    apiKey: result.data.api_key,
    serviceId: result.data.service_id,
    projectName,
    processName,
  };
}

export interface RevokeState {
  error?: string;
  ok?: boolean;
}

/**
 * Ends a service's credential.
 *
 * Nothing is deleted: the service row, its events and its chain all remain,
 * and its history still verifies. Revocation stops it sending anything more,
 * which takes effect on its very next request — there is no cache to expire.
 */
export async function revoke(
  _previous: RevokeState,
  formData: FormData,
): Promise<RevokeState> {
  const serviceId = String(formData.get("service_id") ?? "");
  const reason = String(formData.get("reason") ?? "").trim();

  if (!serviceId) return { error: "Missing service." };

  const result = await revokeService(serviceId, reason || undefined);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true };
}

export interface DeleteServiceState {
  error?: string;
  ok?: boolean;
}

export async function remove(
  _previous: DeleteServiceState,
  formData: FormData,
): Promise<DeleteServiceState> {
  const serviceId = String(formData.get("service_id") ?? "");
  if (!serviceId) return { error: "Missing service." };

  const result = await deleteService(serviceId);
  if (!result.ok) return { error: result.message };

  refresh();
  return { ok: true };
}
