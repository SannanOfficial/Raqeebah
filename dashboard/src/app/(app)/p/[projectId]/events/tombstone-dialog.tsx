"use client";

import { useActionState, useState } from "react";
import { useFormStatus } from "react-dom";

import { tombstone, type ActionState } from "@/actions/events";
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

const CONFIRM_WORD = "redact";

function ConfirmButton({ enabled }: { enabled: boolean }) {
  const { pending } = useFormStatus();
  return (
    <Button type="submit" variant="danger" disabled={!enabled || pending}>
      {pending ? "Redacting…" : "Redact permanently"}
    </Button>
  );
}

export function TombstoneDialog({
  eventId,
  sequence,
}: {
  eventId: string;
  sequence: number;
}) {
  const [typed, setTyped] = useState("");
  const [reason, setReason] = useState("");
  const [state, formAction] = useActionState<ActionState, FormData>(
    tombstone,
    {},
  );
  const { open, setOpen } = useDialogAction(state.ok);

  return (
    <AlertDialog open={open} onOpenChange={setOpen}>
      <AlertDialogTrigger asChild>
        <Button variant="danger" size="sm">
          Redact content
        </Button>
      </AlertDialogTrigger>

      <AlertDialogContent>
        <form action={formAction}>
          <input type="hidden" name="event_id" value={eventId} />

          <AlertDialogHeader>
            <AlertDialogTitle>Redact event {sequence}?</AlertDialogTitle>
            {/* Precisely what happens, because someone is about to destroy
                data on the strength of this sentence. */}
            <AlertDialogDescription asChild>
              <div className="space-y-2 text-sm text-muted-foreground">
                <p>
                  The message and its salt are destroyed permanently. The
                  content cannot be recovered, and without the salt it cannot
                  be confirmed against a copy either.
                </p>
                <p>
                  The event keeps its sequence number and its place in the
                  chain, so verification still passes. This action is itself
                  recorded in the audit log, and it cannot be undone.
                </p>
              </div>
            </AlertDialogDescription>
          </AlertDialogHeader>

          <div className="my-4 space-y-3">
            <div className="space-y-1.5">
              <Label htmlFor={`reason-${eventId}`} className="rq-label text-[0.625rem]">
                Reason (required)
              </Label>
              <Input
                id={`reason-${eventId}`}
                name="reason"
                value={reason}
                onChange={(e) => setReason(e.target.value)}
                placeholder="GDPR erasure request, ticket #4471"
                required
              />
            </div>

            <div className="space-y-1.5">
              <Label htmlFor={`confirm-${eventId}`} className="rq-label text-[0.625rem]">
                Type <span className="rq-data lowercase">{CONFIRM_WORD}</span> to
                confirm
              </Label>
              <Input
                id={`confirm-${eventId}`}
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
            <ConfirmButton
              enabled={typed === CONFIRM_WORD && reason.trim().length > 0}
            />
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  );
}
