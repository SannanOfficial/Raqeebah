"use client";

import { useActionState, useState } from "react";
import { useFormStatus } from "react-dom";

import { revoke, type RevokeState } from "@/actions/services";
import { Button } from "@/components/ui/button";
import { useDialogAction } from "@/lib/use-dialog-action";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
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
      {pending ? "Revoking…" : "Revoke key"}
    </Button>
  );
}

export function RevokeServiceDialog({
  serviceId,
  processName,
}: {
  serviceId: string;
  processName: string;
}) {
  const [typed, setTyped] = useState("");
  const [state, formAction] = useActionState<RevokeState, FormData>(revoke, {});
  const { open, setOpen } = useDialogAction(state.ok);

  return (
    <AlertDialog open={open} onOpenChange={setOpen}>
      <AlertDialogTrigger asChild>
        <Button variant="danger" size="sm">
          Revoke
        </Button>
      </AlertDialogTrigger>

      <AlertDialogContent>
        <form action={formAction}>
          <input type="hidden" name="service_id" value={serviceId} />

          <AlertDialogHeader>
            <AlertDialogTitle>Revoke {processName}?</AlertDialogTitle>
            <AlertDialogDescription asChild>
              <div className="space-y-2 text-sm text-muted-foreground">
                <p>
                  The key stops working on its next request. Anything still
                  sending with it will start failing immediately.
                </p>
                <p>
                  No data is removed. The events already recorded keep their
                  place in the chain and still verify. This cannot be undone —
                  restoring the service means registering it again with a new
                  key.
                </p>
              </div>
            </AlertDialogDescription>
          </AlertDialogHeader>

          <div className="my-4 space-y-3">
            <div className="space-y-1.5">
              <Label
                htmlFor={`revoke-reason-${serviceId}`}
                className="rq-label text-[0.625rem]"
              >
                Reason (optional)
              </Label>
              <Input
                id={`revoke-reason-${serviceId}`}
                name="reason"
                placeholder="Key leaked in a public repository"
              />
            </div>

            <div className="space-y-1.5">
              <Label
                htmlFor={`revoke-confirm-${serviceId}`}
                className="rq-label text-[0.625rem]"
              >
                Type <span className="rq-data">{processName}</span> to confirm
              </Label>
              <Input
                id={`revoke-confirm-${serviceId}`}
                value={typed}
                onChange={(e) => setTyped(e.target.value)}
                autoComplete="off"
                className="rq-data"
              />
            </div>

            {state.error ? (
              <p role="alert" className="text-sm text-danger">
                {state.error}
              </p>
            ) : null}
          </div>

          <AlertDialogFooter>
            <AlertDialogCancel asChild>
              <Button type="button" variant="ghost">
                Cancel
              </Button>
            </AlertDialogCancel>
            <ConfirmButton enabled={typed === processName} />
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  );
}
