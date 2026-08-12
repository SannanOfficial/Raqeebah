"use client";

import { useActionState } from "react";
import { useFormStatus } from "react-dom";

import { remove, type DeleteServiceState } from "@/actions/services";
import { Button } from "@/components/ui/button";
import { useDialogAction } from "@/lib/use-dialog-action";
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

function ConfirmButton() {
  const { pending } = useFormStatus();
  return (
    <Button type="submit" variant="danger" disabled={pending}>
      {pending ? "Deleting…" : "Delete service"}
    </Button>
  );
}

export function DeleteServiceDialog({
  serviceId,
  processName,
  hasEvents,
}: {
  serviceId: string;
  processName: string;
  hasEvents: boolean;
}) {
  const [state, formAction] = useActionState<DeleteServiceState, FormData>(
    remove,
    {},
  );
  const { open, setOpen } = useDialogAction(state.ok);

  if (hasEvents) {
    return (
      <Button
        variant="ghost"
        size="sm"
        disabled
        title="Services that have recorded events cannot be deleted. Revoke instead."
      >
        Delete
      </Button>
    );
  }

  return (
    <AlertDialog open={open} onOpenChange={setOpen}>
      <AlertDialogTrigger asChild>
        <Button variant="ghost" size="sm">
          Delete
        </Button>
      </AlertDialogTrigger>

      <AlertDialogContent>
        <form action={formAction}>
          <input type="hidden" name="service_id" value={serviceId} />

          <AlertDialogHeader>
            <AlertDialogTitle>Delete {processName}?</AlertDialogTitle>
            <AlertDialogDescription>
              It has never recorded anything, so nothing is lost. Its key stops
              working and the registration is removed. This cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>

          {state.error ? (
            <p role="alert" className="my-4 text-sm text-danger">
              {state.error}
            </p>
          ) : null}

          <AlertDialogFooter className="mt-4">
            <AlertDialogCancel asChild>
              <Button type="button" variant="ghost">
                Cancel
              </Button>
            </AlertDialogCancel>
            <ConfirmButton />
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  );
}
