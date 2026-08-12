"use server";

import { refresh } from "next/cache";
import { redirect } from "next/navigation";

import { createProject, deleteProject } from "@/lib/api/resources";

export interface CreateProjectState {
  error?: string;
  projectId?: string;
  name?: string;
}

/**
 * Creates an empty project.
 *
 * Distinct from registering a service, which also creates a project when the
 * name is new. This one rejects a name that already exists rather than
 * returning it, so the audit entry it writes always describes something that
 * did not exist a moment ago.
 */
export async function create(
  _previous: CreateProjectState,
  formData: FormData,
): Promise<CreateProjectState> {
  const name = String(formData.get("name") ?? "").trim();
  if (!name) return { error: "A project name is required." };

  const result = await createProject(name);
  if (!result.ok) return { error: result.message };

  refresh();

  return { projectId: result.data.id, name: result.data.name };
}

export interface DeleteProjectState {
  error?: string;
}

/**
 * Removes a project and its services.
 *
 * The server refuses while any service has recorded something, so this only
 * ever removes rows nothing points at.
 */
export async function remove(
  _previous: DeleteProjectState,
  formData: FormData,
): Promise<DeleteProjectState> {
  const projectId = String(formData.get("project_id") ?? "");
  if (!projectId) return { error: "Missing project." };

  const result = await deleteProject(projectId);
  if (!result.ok) return { error: result.message };

  redirect("/projects");
}
