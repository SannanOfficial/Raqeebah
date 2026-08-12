import type { Metadata } from "next";
import Link from "next/link";
import { ArrowRightIcon } from "lucide-react";

import { AppHeader } from "@/components/chrome/app-header";
import { Timestamp } from "@/components/data/timestamp";
import { EmptyState } from "@/components/data/empty-state";
import { NewProjectDialog } from "./new-project";
import { listProjects } from "@/lib/api/resources";
import { currentUser, can } from "@/lib/session";
import { formatCount } from "@/lib/format";

export const metadata: Metadata = { title: "Projects" };

export default async function ProjectsPage() {
  const [projects, user] = await Promise.all([listProjects(), currentUser()]);

  return (
    <>
      <AppHeader />

      <main className="mx-auto w-full max-w-4xl flex-1 px-4 py-10">
        <div className="flex flex-wrap items-end justify-between gap-3 border-b border-rule pb-4">
          <div>
            <h1 className="text-xl font-semibold tracking-tight">Projects</h1>
            <p className="mt-1 text-sm text-muted-foreground">
              {user.role === "viewer"
                ? "The projects you have been given access to."
                : "Every project on this instance."}
            </p>
          </div>
          {can.createProject(user.role) ? <NewProjectDialog /> : null}
        </div>

        {projects.length === 0 ? (
          <EmptyState
            title="No projects yet"
            description={
              can.createProject(user.role)
                ? "Create one to start registering services."
                : "You have not been added to any project yet. An administrator can grant you access."
            }
          />
        ) : (
          <ul className="mt-2">
            {projects.map((project) => (
              <li key={project.id}>
                <Link
                  href={`/p/${project.id}`}
                  className="group flex items-center gap-4 border-b border-rule px-1 py-4 transition-colors hover:bg-surface"
                >
                  <div className="min-w-0 flex-1">
                    <span className="block truncate font-medium">
                      {project.name}
                    </span>
                    <span className="mt-0.5 block text-xs text-muted-foreground">
                      {formatCount(project.service_count)}{" "}
                      {project.service_count === 1 ? "service" : "services"}
                      {" · created "}
                      <Timestamp value={project.created_at} relative />
                    </span>
                  </div>
                  <ArrowRightIcon
                    aria-hidden
                    className="size-4 shrink-0 text-muted-foreground transition-colors group-hover:text-flood"
                  />
                </Link>
              </li>
            ))}
          </ul>
        )}
      </main>
    </>
  );
}
