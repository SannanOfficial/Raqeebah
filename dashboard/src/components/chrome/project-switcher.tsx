"use client";

import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import { CheckIcon, ChevronsUpDownIcon } from "lucide-react";

import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { ProjectRecord } from "@/lib/api/types";
import { formatCount } from "@/lib/format";

const SECTIONS = ["events", "runs", "services", "integrity"] as const;

export function ProjectSwitcher({
  projects,
  currentId,
}: {
  projects: ProjectRecord[];
  currentId?: string;
}) {
  const router = useRouter();
  const segments = useSelectedLayoutSegments();

  const current = projects.find((p) => p.id === currentId);

  // Switching project keeps you on the same section rather than dumping you at
  // an overview — "the same view, other project" is almost always the intent.
  const section = segments.find((s) =>
    (SECTIONS as readonly string[]).includes(s),
  );

  function go(id: string) {
    router.push(section ? `/p/${id}/${section}` : `/p/${id}`);
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger className="inline-flex min-w-0 items-center gap-1.5 border border-transparent px-1.5 py-1 text-sm transition-colors outline-none hover:border-rule data-[state=open]:border-rule">
        <span className="truncate">
          {current?.name ?? (
            <span className="text-muted-foreground">Select a project</span>
          )}
        </span>
        <ChevronsUpDownIcon
          className="size-3 shrink-0 text-muted-foreground"
          aria-hidden
        />
      </DropdownMenuTrigger>

      <DropdownMenuContent align="start" className="w-64">
        <DropdownMenuLabel className="rq-label text-[0.625rem] text-muted-foreground">
          Projects
        </DropdownMenuLabel>
        <DropdownMenuSeparator />

        {projects.map((project) => (
          <DropdownMenuItem
            key={project.id}
            onSelect={() => go(project.id)}
            className="justify-between gap-3"
          >
            <span className="flex min-w-0 items-center gap-2">
              <CheckIcon
                aria-hidden
                className={
                  project.id === currentId ? "opacity-100" : "opacity-0"
                }
              />
              <span className="truncate">{project.name}</span>
            </span>
            <span className="rq-data shrink-0 text-xs text-muted-foreground">
              {formatCount(project.service_count)}
            </span>
          </DropdownMenuItem>
        ))}

        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => router.push("/projects")}>
          All projects
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
