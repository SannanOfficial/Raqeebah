import "server-only";

import { notFound } from "next/navigation";

import { apiFetch, apiRequire, type ApiResult } from "./client";
import type {
  Capabilities,
  EventRecord,
  SimilarResponse,
  AnalyticsResponse,
  AuditPage,
  AuditVerificationReport,
  EventPage,
  Identity,
  LoginResponse,
  ProjectRecord,
  RegisterServiceResponse,
  RevokeServiceResponse,
  RunPage,
  ServiceRecord,
  TombstoneResponse,
  UserRecord,
  VerificationReport,
} from "./types";

/* ---------------------------------------------------------------- identity */

/**
 * Who the current session belongs to.
 *
 * Asked of the server on every request rather than cached client-side.
 * Changing a role and revoking sessions both destroy the target's sessions, so
 * a cached copy would keep asserting a role its holder no longer has.
 */
export function getIdentity(): Promise<Identity> {
  return apiRequire<Identity>("/auth/me");
}

/** Returns the failure rather than redirecting, for callers that must not. */
export function tryGetIdentity(): Promise<ApiResult<Identity>> {
  return apiFetch<Identity>("/auth/me");
}

export function login(
  email: string,
  password: string,
): Promise<ApiResult<LoginResponse>> {
  return apiFetch<LoginResponse>("/auth/login", {
    method: "POST",
    auth: "none",
    body: { email, password },
  });
}

export function logout(): Promise<ApiResult<unknown>> {
  return apiFetch("/auth/logout", { method: "POST" });
}

/* ---------------------------------------------------------------- projects */

export function listProjects(): Promise<ProjectRecord[]> {
  return apiRequire<ProjectRecord[]>("/projects");
}

export function deleteProject(
  projectId: string,
): Promise<ApiResult<{ project_id: string; name: string; services_deleted: number }>> {
  return apiFetch(`/projects/${encodeURIComponent(projectId)}`, {
    method: "DELETE",
  });
}

/** Rejects a name that already exists rather than returning that project. */
export function createProject(
  name: string,
): Promise<ApiResult<ProjectRecord>> {
  return apiFetch<ProjectRecord>("/projects", {
    method: "POST",
    body: { name },
  });
}

/**
 * One project by id.
 *
 * There is no single-project endpoint, and adding one would duplicate the
 * scoping logic. Filtering the list is correct and cheap: it is already
 * membership-scoped, so a project the caller may not see is simply absent, and
 * `notFound()` matches what every other endpoint returns for that case.
 */
export async function getProject(id: string): Promise<ProjectRecord> {
  const projects = await listProjects();
  const project = projects.find((p) => p.id === id);
  if (!project) notFound();
  return project;
}

/* ---------------------------------------------------------------- services */

export function listServices(projectId: string): Promise<ServiceRecord[]> {
  return apiRequire<ServiceRecord[]>(
    `/projects/${encodeURIComponent(projectId)}/services`,
  );
}

export function registerService(
  projectName: string,
  processName: string,
): Promise<ApiResult<RegisterServiceResponse>> {
  return apiFetch<RegisterServiceResponse>("/services/register", {
    method: "POST",
    body: { project_name: projectName, process_name: processName },
  });
}

export function deleteService(
  serviceId: string,
): Promise<ApiResult<{ service_id: string; process_name: string }>> {
  return apiFetch(`/services/${encodeURIComponent(serviceId)}`, {
    method: "DELETE",
  });
}

export function revokeService(
  serviceId: string,
  reason?: string,
): Promise<ApiResult<RevokeServiceResponse>> {
  return apiFetch<RevokeServiceResponse>(
    `/services/${encodeURIComponent(serviceId)}/revoke`,
    // The body is required even though `reason` is not.
    { method: "POST", body: { reason: reason || null } },
  );
}

/* ------------------------------------------------------------------ events */

/**
 * `service_id` and `status` are repeated keys, and `_not` is their exclusion
 * counterpart. Every array field passes through `buildUrl`'s append path, so a
 * two-value filter reaches the server as two parameters rather than the last
 * one written.
 */
export type EventQuery = {
  project_id: string;
  service_id?: readonly string[];
  service_id_not?: readonly string[];
  run_id?: string;
  status?: readonly string[];
  status_not?: readonly string[];
  metadata?: string;
  search?: string;
  contains?: string;
  from?: string;
  to?: string;
  time_source?: string;
  cursor?: string;
  limit?: number;
}

export function listEvents(query: EventQuery): Promise<EventPage> {
  return apiRequire<EventPage>("/events", { query });
}

export function tryListEvents(query: EventQuery): Promise<ApiResult<EventPage>> {
  return apiFetch<EventPage>("/events", { query });
}

export function tombstoneEvent(
  eventId: string,
  reason: string,
): Promise<ApiResult<TombstoneResponse>> {
  return apiFetch<TombstoneResponse>(
    `/events/${encodeURIComponent(eventId)}/tombstone`,
    { method: "POST", body: { reason } },
  );
}

/* -------------------------------------------------------------------- runs */

export type RunQuery = {
  project_id: string;
  service_id?: readonly string[];
  service_id_not?: readonly string[];
  metadata?: string;
  search?: string;
  contains?: string;
  from?: string;
  to?: string;
  time_source?: string;
  outcome?: readonly string[];
  outcome_not?: readonly string[];
  cursor?: string;
  limit?: number;
}

export function listRuns(query: RunQuery): Promise<RunPage> {
  return apiRequire<RunPage>("/runs", { query });
}

export function tryListRuns(query: RunQuery): Promise<ApiResult<RunPage>> {
  return apiFetch<RunPage>("/runs", { query });
}

/* --------------------------------------------------------------- analytics */

export type AnalyticsQuery = {
  project_id: string;
  service_id?: readonly string[];
  from?: string;
  to?: string;
  bucket_source?: string;
}

export function getAnalytics(
  query: AnalyticsQuery,
): Promise<ApiResult<AnalyticsResponse>> {
  return apiFetch<AnalyticsResponse>("/analytics", { query });
}

/* ------------------------------------------------------------ verification */

export function verifyService(
  serviceId: string,
): Promise<ApiResult<VerificationReport>> {
  return apiFetch<VerificationReport>(
    `/verify/${encodeURIComponent(serviceId)}`,
    // Walks the whole chain, so it can outlast the default timeout on a
    // service with a lot of history.
    { timeoutMs: 60_000 },
  );
}

export function verifyAudit(): Promise<ApiResult<AuditVerificationReport>> {
  return apiFetch<AuditVerificationReport>("/verify/audit", {
    timeoutMs: 60_000,
  });
}

/* ------------------------------------------------------------------- audit */

export type AuditQuery = {
  action?: readonly string[];
  action_not?: readonly string[];
  actor_email?: readonly string[];
  actor_email_not?: readonly string[];
  target_id?: string;
  from?: string;
  to?: string;
  cursor?: number;
  limit?: number;
}

export function listAudit(query: AuditQuery = {}): Promise<ApiResult<AuditPage>> {
  return apiFetch<AuditPage>("/audit", { query });
}

/* ------------------------------------------------------------------- users */

export function listUsers(): Promise<ApiResult<UserRecord[]>> {
  return apiFetch<UserRecord[]>("/users");
}

export function createUser(
  email: string,
  password: string,
  role: string,
): Promise<ApiResult<UserRecord>> {
  return apiFetch<UserRecord>("/users", {
    method: "POST",
    body: { email, password, role },
  });
}

export function updateUserRole(
  userId: string,
  role: string,
): Promise<ApiResult<UserRecord>> {
  return apiFetch<UserRecord>(`/users/${encodeURIComponent(userId)}/role`, {
    method: "PUT",
    body: { role },
  });
}

export function deleteUser(userId: string): Promise<ApiResult<unknown>> {
  return apiFetch(`/users/${encodeURIComponent(userId)}`, { method: "DELETE" });
}

export function revokeUserSessions(
  userId: string,
): Promise<ApiResult<{ ok: boolean; sessions_ended: number }>> {
  return apiFetch(`/users/${encodeURIComponent(userId)}/sessions`, {
    method: "DELETE",
  });
}

export function addMembership(
  userId: string,
  projectId: string,
): Promise<ApiResult<unknown>> {
  return apiFetch(`/users/${encodeURIComponent(userId)}/memberships`, {
    method: "POST",
    body: { project_id: projectId },
  });
}

export function removeMembership(
  userId: string,
  projectId: string,
): Promise<ApiResult<unknown>> {
  return apiFetch(
    `/users/${encodeURIComponent(userId)}/memberships/${encodeURIComponent(projectId)}`,
    { method: "DELETE" },
  );
}

export function getCapabilities(): Promise<ApiResult<Capabilities>> {
  return apiFetch("/capabilities");
}

export function findSimilar(query: {
  project_id: string;
  like_event_id?: string;
  text?: string;
  service_id?: readonly string[];
  limit?: number;
}): Promise<ApiResult<SimilarResponse>> {
  return apiFetch("/events/similar", { method: "POST", body: query });
}

/**
 * One event, for showing what a similarity search is comparing against.
 *
 * Goes through the project-scoped list rather than an id lookup, so a reader
 * cannot probe for events outside their projects.
 */
export async function tryGetEvent(
  projectId: string,
  eventId: string,
): Promise<ApiResult<EventRecord>> {
  const page = await tryListEvents({ project_id: projectId, limit: 500 });
  if (!page.ok) return page;

  const found = page.data.events.find((e) => e.id === eventId);
  if (!found) {
    return {
      ok: false,
      status: 404,
      code: "not_found",
      message: "Event not found.",
    };
  }

  return { ok: true, status: 200, data: found };
}
