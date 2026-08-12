import type { Metadata } from "next";

import {
  Table,
  TableBody,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { ErrorPanel } from "@/components/data/error-panel";
import { CreateUserDialog } from "./create-user";
import { UserRow } from "./user-row";
import { listProjects, listUsers } from "@/lib/api/resources";
import { currentUser } from "@/lib/session";

export const metadata: Metadata = { title: "Users" };

export default async function UsersPage() {
  const [me, users, projects] = await Promise.all([
    currentUser(),
    listUsers(),
    listProjects(),
  ]);

  if (!users.ok) {
    return (
      <main className="mx-auto w-full max-w-5xl flex-1 px-4 py-6">
        <ErrorPanel
          title="Could not load users"
          code={users.code}
          message={users.message}
        />
      </main>
    );
  }

  return (
    <main className="mx-auto w-full max-w-5xl flex-1 px-4 py-6">
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-rule pb-4">
        <div>
          <h1 className="text-lg font-semibold tracking-tight">Users</h1>
          <p className="mt-0.5 text-sm text-muted-foreground">
            Who can read this instance, and how much of it.
          </p>
        </div>
        <CreateUserDialog actorRole={me.role} />
      </div>

      <div className="mt-6 overflow-x-auto border border-rule">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Email</TableHead>
              <TableHead className="w-36">Role</TableHead>
              <TableHead className="w-44">Created</TableHead>
              <TableHead className="w-52" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {users.data.map((user) => (
              <UserRow
                key={user.id}
                user={user}
                actor={me}
                projects={projects}
              />
            ))}
          </TableBody>
        </Table>
      </div>

    </main>
  );
}
