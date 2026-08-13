import type { Route } from "next";

import { AppHeader } from "@/components/chrome/app-header";
import { getCapabilities, getProject } from "@/lib/api/resources";

export default async function ProjectLayout({
  children,
  params,
}: LayoutProps<"/p/[projectId]">) {
  const { projectId } = await params;

  // Resolves membership as a side effect: a project the reader may not see is
  // absent from the list, and this 404s rather than rendering empty chrome
  // around a forbidden page.
  await getProject(projectId);

  // The tab is absent rather than present-and-failing when the server cannot
  // do it. A control that always errors is worse than no control.
  const capabilities = await getCapabilities();
  const similarity = capabilities.ok && capabilities.data.vector;

  const tabs = [
    { href: `/p/${projectId}` as Route, label: "Overview", exact: true },
    { href: `/p/${projectId}/events` as Route, label: "Events" },
    { href: `/p/${projectId}/runs` as Route, label: "Runs" },
    { href: `/p/${projectId}/services` as Route, label: "Services" },
    { href: `/p/${projectId}/compare` as Route, label: "Compare" },
    ...(similarity
      ? [{ href: `/p/${projectId}/similar` as Route, label: "Similarity search" }]
      : []),
    { href: `/p/${projectId}/integrity` as Route, label: "Integrity" },
  ];

  return (
    <>
      <AppHeader projectId={projectId} tabs={tabs} />
      {children}
    </>
  );
}
