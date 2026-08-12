"use client";

import { useActionState, useState } from "react";
import { ChevronRightIcon } from "lucide-react";

import {
  changeRole,
  endSessions,
  grantProject,
  remove,
  revokeProject,
  type UserActionState,
} from "@/actions/users";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { TableCell, TableRow } from "@/components/ui/table";
import { Timestamp } from "@/components/data/timestamp";
import type { Identity, ProjectRecord, Role, UserRecord } from "@/lib/api/types";
import { cn } from "@/lib/utils";

/**
 * Mirrors the server's `can_act_on`.
 *
 * Superadmin may act on anyone but another superadmin; an admin only on
 * viewers; a viewer on nobody. Hiding the controls is a courtesy — the server
 * refuses regardless, and this only keeps the page from offering something
 * that would fail.
 */
function canActOn(actor: Role, target: Role): boolean {
  if (actor === "superadmin") return target !== "superadmin";
  if (actor === "admin") return target === "viewer";
  return false;
}

export function UserRow({
  user,
  actor,
  projects,
}: {
  user: UserRecord;
  actor: Identity;
  projects: ProjectRecord[];
}) {
  const [open, setOpen] = useState(false);
  const isSelf = user.id === actor.id;
  const mayAct = canActOn(actor.role, user.role) && !isSelf;

  return (
    <>
      <TableRow className={cn(open && "bg-surface")}>
        <TableCell className="text-sm">
          <button
            type="button"
            onClick={() => setOpen((v) => !v)}
            className="flex items-center gap-1.5 text-left"
          >
            <ChevronRightIcon
              aria-hidden
              className={cn(
                "size-3 shrink-0 text-muted-foreground transition-transform",
                open && "rotate-90",
              )}
            />
            <span className="truncate">{user.email}</span>
            {isSelf ? (
              <span className="rq-label text-[0.5625rem] text-muted-foreground">
                you
              </span>
            ) : null}
          </button>
        </TableCell>

        <TableCell>
          <Badge variant={user.role === "superadmin" ? "ink" : "neutral"}>
            {user.role}
          </Badge>
        </TableCell>

        <TableCell className="text-xs text-muted-foreground">
          <Timestamp value={user.created_at} />
        </TableCell>

        <TableCell>
          {mayAct ? (
            <RowActions user={user} actorRole={actor.role} />
          ) : (
            <span className="text-xs text-muted-foreground">
              {isSelf ? "—" : "not yours to change"}
            </span>
          )}
        </TableCell>
      </TableRow>

      {open ? (
        <TableRow className="bg-surface">
          <TableCell colSpan={4} className="p-0">
            <Memberships
              user={user}
              projects={projects}
              editable={mayAct && user.role === "viewer"}
            />
          </TableCell>
        </TableRow>
      ) : null}
    </>
  );
}

function RowActions({
  user,
  actorRole,
}: {
  user: UserRecord;
  actorRole: Role;
}) {
  const [roleState, roleAction] = useActionState<UserActionState, FormData>(
    changeRole,
    {},
  );
  const [sessionState, sessionAction] = useActionState<UserActionState, FormData>(
    endSessions,
    {},
  );
  const [deleteState, deleteAction] = useActionState<UserActionState, FormData>(
    remove,
    {},
  );

  const roles: Role[] =
    actorRole === "superadmin" ? ["viewer", "admin"] : ["viewer"];

  const message = roleState.message ?? sessionState.message;
  const error = roleState.error ?? sessionState.error ?? deleteState.error;

  return (
    <div className="space-y-1">
      <div className="flex items-center gap-1.5">
        <form action={roleAction}>
          <input type="hidden" name="user_id" value={user.id} />
          <NativeSelect
            name="role"
            defaultValue={user.role}
            aria-label={`Role for ${user.email}`}
            className="w-28"
            onChange={(e) => e.currentTarget.form?.requestSubmit()}
          >
            {roles.map((role) => (
              <option key={role} value={role}>
                {role}
              </option>
            ))}
          </NativeSelect>
        </form>

        <form action={sessionAction}>
          <input type="hidden" name="user_id" value={user.id} />
          <Button
            type="submit"
            variant="ghost"
            size="sm"
            title="Sign this user out everywhere"
          >
            Sign out
          </Button>
        </form>

        <form action={deleteAction}>
          <input type="hidden" name="user_id" value={user.id} />
          <Button type="submit" variant="ghost" size="sm" className="text-danger">
            Delete
          </Button>
        </form>
      </div>

      {message ? (
        <p className="text-xs text-muted-foreground">{message}</p>
      ) : null}
      {error ? (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      ) : null}
    </div>
  );
}

function Memberships({
  user,
  projects,
  editable,
}: {
  user: UserRecord;
  projects: ProjectRecord[];
  editable: boolean;
}) {
  const [grantState, grantAction] = useActionState<UserActionState, FormData>(
    grantProject,
    {},
  );
  const [revokeState, revokeAction] = useActionState<UserActionState, FormData>(
    revokeProject,
    {},
  );

  if (user.role !== "viewer") {
    return (
      <div className="border-t border-rule px-4 py-3 text-xs text-muted-foreground">
        {user.role === "superadmin" ? "The superadmin" : "An admin"} sees every
        project, so memberships do not apply.
      </div>
    );
  }

  return (
    <div className="border-t border-rule px-4 py-3">
      <p className="rq-label text-[0.625rem] text-muted-foreground">
        Project access
      </p>

      {/*
        The server exposes no way to read a viewer's memberships, so this lists
        every project with grant and revoke offered for each, rather than
        showing which are already on. Both calls are idempotent, so pressing
        the one that is already true is harmless.
      */}
      <ul className="mt-2 space-y-1.5">
        {projects.map((project) => (
          <li key={project.id} className="flex items-center gap-2 text-sm">
            <span className="min-w-0 flex-1 truncate">{project.name}</span>
            {editable ? (
              <>
                <form action={grantAction}>
                  <input type="hidden" name="user_id" value={user.id} />
                  <input type="hidden" name="project_id" value={project.id} />
                  <Button type="submit" variant="ghost" size="sm">
                    Grant
                  </Button>
                </form>
                <form action={revokeAction}>
                  <input type="hidden" name="user_id" value={user.id} />
                  <input type="hidden" name="project_id" value={project.id} />
                  <Button
                    type="submit"
                    variant="ghost"
                    size="sm"
                    className="text-muted-foreground"
                  >
                    Revoke
                  </Button>
                </form>
              </>
            ) : null}
          </li>
        ))}
      </ul>

      {grantState.error ?? revokeState.error ? (
        <p role="alert" className="mt-2 text-xs text-danger">
          {grantState.error ?? revokeState.error}
        </p>
      ) : null}
    </div>
  );
}
