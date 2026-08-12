"use client";

import { useActionState, useState } from "react";
import { useFormStatus } from "react-dom";

import { remove, type DeleteProjectState } from "@/actions/projects";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { plural } from "@/lib/format";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog";

function ConfirmButton({ enabled }: { enabled: boolean }) {
  const { pending } = useFormStatus();
  return (
    <Button type="submit" variant="danger" disabled={!enabled || pending}>
      {pending ? "Deleting…" : "Delete project"}
    </Button>
  );
}

export function DeleteProjectDialog({
  projectId,
  projectName,
  serviceCount,
  blockedBy,
}: {
  projectId: string;
  projectName: string;
  serviceCount: number;
  /** The first service that has recorded something, if any. */
  blockedBy?: string;
}) {
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState("");
  const [state, formAction] = useActionState<DeleteProjectState, FormData>(
    remove,
    {},
  );

  if (blockedBy) {
    return (
      <Button
        variant="ghost"
        size="sm"
        disabled
        title={`${blockedBy} has recorded events. A project can only be deleted while all of its services are empty.`}
      >
        Delete project
      </Button>
    );
  }

  return (
    <AlertDialog open={open} onOpenChange={setOpen}>
      <AlertDialogTrigger asChild>
        <Button variant="ghost" size="sm">
          Delete project
        </Button>
      </AlertDialogTrigger>

      <AlertDialogContent>
        <form action={formAction}>
          <input type="hidden" name="project_id" value={projectId} />

          <AlertDialogHeader>
            <AlertDialogTitle>Delete {projectName}?</AlertDialogTitle>
            <AlertDialogDescription>
              {serviceCount === 0
                ? "It holds no services."
                : `Its ${plural(serviceCount, "service")} go with it. None of them has recorded anything, so nothing is lost.`}{" "}
              Anyone whose access came through this project loses it. This
              cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>

          <div className="my-4 space-y-1.5">
            <Label htmlFor="delete-project-confirm" className="rq-label text-[0.625rem]">
              Type <span className="rq-data">{projectName}</span> to confirm
            </Label>
            <Input
              id="delete-project-confirm"
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              autoComplete="off"
              className="rq-data"
            />
          </div>

          {state.error ? (
            <p role="alert" className="mb-4 text-sm text-danger">
              {state.error}
            </p>
          ) : null}

          <AlertDialogFooter>
            <AlertDialogCancel asChild>
              <Button type="button" variant="ghost">
                Cancel
              </Button>
            </AlertDialogCancel>
            <ConfirmButton enabled={typed === projectName} />
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  );
}
