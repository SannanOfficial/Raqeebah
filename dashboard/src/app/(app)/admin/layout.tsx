import type { Route } from "next";

import { AppHeader } from "@/components/chrome/app-header";

export default function AdminLayout({ children }: LayoutProps<"/admin">) {
  const tabs = [
    { href: "/admin/users" as Route, label: "Users" },
    { href: "/admin/audit" as Route, label: "Audit log" },
  ];

  return (
    <>
      <AppHeader tabs={tabs} />
      {children}
    </>
  );
}
