import Link from "next/link";

import { ThemeToggle } from "@/components/chrome/theme-toggle";
import { IdentityMenu } from "@/components/chrome/identity-menu";
import { ProjectSwitcher } from "@/components/chrome/project-switcher";
import { currentUser, can } from "@/lib/session";
import { listProjects } from "@/lib/api/resources";
import { NavTabs, type NavTab } from "@/components/chrome/nav-tabs";

/**
 * Two rows, hairline-separated: identity and scope on top, section tabs below.
 *
 * There is no side rail on purpose — the event table is the reason this
 * product exists and it wants every pixel of width.
 */
export async function AppHeader({
  projectId,
  tabs,
}: {
  projectId?: string;
  tabs?: NavTab[];
}) {
  const [user, projects] = await Promise.all([currentUser(), listProjects()]);

  return (
    <header className="sticky top-0 z-30 border-b border-rule bg-paper">
      <div className="flex h-12 items-center gap-3 px-4">
        <Link
          href="/projects"
          className="rq-label shrink-0 text-[0.6875rem] text-flood"
        >
          Raqeebah
        </Link>

        {projects.length > 0 ? (
          <>
            <span aria-hidden className="text-rule">
              /
            </span>
            <ProjectSwitcher projects={projects} currentId={projectId} />
          </>
        ) : null}

        <div className="ml-auto flex items-center gap-1">
          {can.readAuditLog(user.role) ? (
            <>
              <Link
                href="/admin/users"
                className="rq-label px-2 py-1 text-[0.625rem] text-muted-foreground transition-colors hover:text-ink"
              >
                Users
              </Link>
              <Link
                href="/admin/audit"
                className="rq-label px-2 py-1 text-[0.625rem] text-muted-foreground transition-colors hover:text-ink"
              >
                Audit
              </Link>
              <span aria-hidden className="mx-1 h-4 w-px bg-rule" />
            </>
          ) : null}
          <ThemeToggle />
          <IdentityMenu email={user.email} role={user.role} />
        </div>
      </div>

      {tabs && tabs.length > 0 ? <NavTabs tabs={tabs} /> : null}
    </header>
  );
}
