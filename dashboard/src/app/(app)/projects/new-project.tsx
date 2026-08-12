"use client";

import { useActionState } from "react";
import { useFormStatus } from "react-dom";
import { PlusIcon } from "lucide-react";

import { create, type CreateProjectState } from "@/actions/projects";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { useDialogAction } from "@/lib/use-dialog-action";

function SubmitButton() {
  const { pending } = useFormStatus();
  return (
    <Button type="submit" variant="default" disabled={pending}>
      {pending ? "Creating…" : "Create project"}
    </Button>
  );
}

export function NewProjectDialog() {
  const [state, formAction] = useActionState<CreateProjectState, FormData>(
    create,
    {},
  );
  const { open, setOpen } = useDialogAction(Boolean(state.projectId));

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="default" size="sm">
          <PlusIcon aria-hidden />
          New project
        </Button>
      </DialogTrigger>

      <DialogContent>
        <form action={formAction}>
          <DialogHeader>
            <DialogTitle>New project</DialogTitle>
            <DialogDescription>
              Services and their events are scoped to a project, and membership
              is granted per project.
            </DialogDescription>
          </DialogHeader>

          <div className="my-4 space-y-3">
            <div className="space-y-1.5">
              <Label htmlFor="name" className="rq-label text-[0.625rem]">
                Name
              </Label>
              <Input
                id="name"
                name="name"
                placeholder="payments"
                required
                autoFocus
              />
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
