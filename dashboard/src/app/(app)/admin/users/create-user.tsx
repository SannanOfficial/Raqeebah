"use client";

import { useActionState, useState } from "react";
import { useFormStatus } from "react-dom";

import { create, type UserActionState } from "@/actions/users";
import { MIN_PASSWORD_LENGTH } from "@/lib/constants";
import { Button } from "@/components/ui/button";
import { useDialogAction } from "@/lib/use-dialog-action";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect } from "@/components/ui/native-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import type { Role } from "@/lib/api/types";

function SubmitButton() {
  const { pending } = useFormStatus();
  return (
    <Button type="submit" variant="default" disabled={pending}>
      {pending ? "Creating…" : "Create user"}
    </Button>
  );
}

export function CreateUserDialog({ actorRole }: { actorRole: Role }) {
  const [password, setPassword] = useState("");
  const [state, formAction] = useActionState<UserActionState, FormData>(
    create,
    {},
  );
  const { open, setOpen } = useDialogAction(state.ok);

  // An admin may only create viewers; the superadmin may also create admins.
  // Creating another superadmin is refused by the server outright.
  const roles: Role[] =
    actorRole === "superadmin" ? ["viewer", "admin"] : ["viewer"];

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="default" size="sm">
          Add user
        </Button>
      </DialogTrigger>

      <DialogContent>
        <form action={formAction}>
          <DialogHeader>
            <DialogTitle>Add a user</DialogTitle>
            <DialogDescription>
              They sign in with this email and password. There is no invitation
              email — pass the password on yourself.
            </DialogDescription>
          </DialogHeader>

          <div className="my-4 space-y-3">
            <div className="space-y-1.5">
              <Label htmlFor="email" className="rq-label text-[0.625rem]">
                Email
              </Label>
              <Input id="email" name="email" type="email" required autoFocus />
            </div>

            <div className="space-y-1.5">
              <Label htmlFor="password" className="rq-label text-[0.625rem]">
                Password
              </Label>
              <Input
                id="password"
                name="password"
                type="text"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="off"
                className="rq-data"
                required
              />
              <p
                className={
                  password.length > 0 && password.length < MIN_PASSWORD_LENGTH
                    ? "text-xs text-danger"
                    : "text-xs text-muted-foreground"
                }
              >
                {password.length} of {MIN_PASSWORD_LENGTH} characters minimum.
                Shown in the clear so you can copy it.
              </p>
            </div>

            <div className="space-y-1.5">
              <Label htmlFor="role" className="rq-label text-[0.625rem]">
                Role
              </Label>
              <NativeSelect id="role" name="role" defaultValue="viewer">
                {roles.map((role) => (
                  <option key={role} value={role}>
                    {role}
                  </option>
                ))}
              </NativeSelect>
              <p className="text-xs text-muted-foreground">
                A viewer reads only the projects you grant them. An admin reads
                everything and manages services and viewers.
              </p>
            </div>

            {state.error ? (
              <p role="alert" className="text-sm text-danger">
                {state.error}
              </p>
            ) : null}
          </div>

          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => setOpen(false)}>
              Cancel
            </Button>
            <SubmitButton />
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
