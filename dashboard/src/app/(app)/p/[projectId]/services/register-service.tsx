"use client";

import { useActionState, useState } from "react";
import { useFormStatus } from "react-dom";
import { CheckIcon, CopyIcon, KeyRoundIcon } from "lucide-react";

import { register, type RegisterState } from "@/actions/services";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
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

function SubmitButton() {
  const { pending } = useFormStatus();
  return (
    <Button type="submit" variant="default" disabled={pending}>
      {pending ? "Registering…" : "Register service"}
    </Button>
  );
}

export function RegisterServiceDialog({
  projectName,
}: {
  projectName: string;
}) {
  const [open, setOpen] = useState(false);
  const [state, formAction] = useActionState<RegisterState, FormData>(
    register,
    {},
  );

  function onOpenChange(next: boolean) {
    // Once a key exists, the dialog is the only place it will ever be shown.
    // Closing it must be a deliberate act, handled by the reveal panel.
    if (!next && state.apiKey) return;
    setOpen(next);
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogTrigger asChild>
        <Button variant="default" size="sm">
          Register service
        </Button>
      </DialogTrigger>

      <DialogContent
        showCloseButton={!state.apiKey}
        onEscapeKeyDown={(e) => state.apiKey && e.preventDefault()}
        onPointerDownOutside={(e) => state.apiKey && e.preventDefault()}
        onInteractOutside={(e) => state.apiKey && e.preventDefault()}
      >
        {state.apiKey ? (
          <KeyReveal
            apiKey={state.apiKey}
            serviceId={state.serviceId ?? ""}
            projectName={state.projectName ?? projectName}
            processName={state.processName ?? "the service"}
            onDone={() => {
              setOpen(false);
              // The action state keeps the key until the component unmounts;
              // a full reload is the simplest way to be sure it is gone.
              window.location.reload();
            }}
          />
        ) : (
          <form action={formAction}>
            <DialogHeader>
              <DialogTitle>Register a service</DialogTitle>
              <DialogDescription>
                One process, with an API key of its own.
              </DialogDescription>
            </DialogHeader>

            <div className="my-4 space-y-3">
              <div className="space-y-1.5">
                <Label htmlFor="project_name" className="rq-label text-[0.625rem]">
                  Project
                </Label>
                <Input
                  id="project_name"
                  name="project_name"
                  defaultValue={projectName}
                  required
                />
              </div>

              <div className="space-y-1.5">
                <Label htmlFor="process_name" className="rq-label text-[0.625rem]">
                  Process name
                </Label>
                <Input
                  id="process_name"
                  name="process_name"
                  placeholder="billing-worker"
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
              <Button
                type="button"
                variant="ghost"
                onClick={() => setOpen(false)}
              >
                Cancel
              </Button>
              <SubmitButton />
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

/**
 * Quotes a name for the shell.
 *
 * Project and process names are free text, so a space or an apostrophe in one
 * would silently split the command into the wrong arguments. Mirrors
 * `shell_quote` in `crates/cli/src/init.rs`, which formats the same command
 * when it has to suggest a correction.
 */
function quote(name: string): string {
  if (name.length > 0 && /^[A-Za-z0-9._-]+$/.test(name)) return name;
  return `'${name.replaceAll("'", `'\\''`)}'`;
}

/**
 * The one moment the API key is visible.
 *
 * The server stores only a hash, so there is no "show it again" — losing it
 * means registering a new service. Dismissal is therefore gated behind an
 * explicit acknowledgement, and every accidental route out of the dialog
 * (escape, the close button, clicking away) is disabled while it is open.
 */
function KeyReveal({
  apiKey,
  serviceId,
  projectName,
  processName,
  onDone,
}: {
  apiKey: string;
  serviceId: string;
  projectName: string;
  processName: string;
  onDone: () => void;
}) {
  const [copied, setCopied] = useState<"key" | "command" | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);

  async function copy(what: "key" | "command", text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(what);
    } catch {
      // Clipboard refused; both values are selectable on screen.
    }
  }

  const command = `raqeebah init service ${quote(projectName)} ${quote(processName)} --service-id ${serviceId}`;

  return (
    <>
      <DialogHeader>
        <DialogTitle className="flex items-center gap-2">
          <KeyRoundIcon className="size-4 text-flood" aria-hidden />
          API key for {processName}
        </DialogTitle>
        <DialogDescription>
          Shown once and never again. If it is lost, register the service
          afresh.
        </DialogDescription>
      </DialogHeader>

      <div className="my-4 min-w-0">
        <div className="flex items-stretch border border-flood">
          {/* Wrapped rather than scrolled: this is the only time the key is
              visible, so all of it should be, without anyone having to
              discover a scrollbar. */}
          <code className="rq-data min-w-0 flex-1 p-2.5 text-xs break-all">
            {apiKey}
          </code>
          <button
            type="button"
            onClick={() => copy("key", apiKey)}
            className="flex shrink-0 items-center gap-1.5 self-stretch border-l border-flood bg-flood px-3 text-xs text-on-flood transition-opacity hover:opacity-90"
          >
            {copied === "key" ? (
              <CheckIcon className="size-3.5" aria-hidden />
            ) : (
              <CopyIcon className="size-3.5" aria-hidden />
            )}
            {copied === "key" ? "Copied" : "Copy"}
          </button>
        </div>

        {/* The names are how the CLI finds this service, and they are not sent
            with events — so a mistyped one is only discovered much later, if at
            all. Offering the command rather than the names removes the
            transcription. It holds no secret, so it copies freely. */}
        <div className="mt-4 min-w-0">
          <p className="rq-label text-[0.625rem] text-muted-foreground">
            Then, on the machine that runs {processName}
          </p>
          <div className="mt-1.5 flex items-stretch border border-rule">
            <code className="rq-data min-w-0 flex-1 p-2.5 text-xs break-all">
              {command}
            </code>
            <button
              type="button"
              onClick={() => copy("command", command)}
              className="flex shrink-0 items-center gap-1.5 self-stretch border-l border-rule bg-surface px-3 text-xs transition-colors hover:bg-paper"
            >
              {copied === "command" ? (
                <CheckIcon className="size-3.5" aria-hidden />
              ) : (
                <CopyIcon className="size-3.5" aria-hidden />
              )}
              {copied === "command" ? "Copied" : "Copy"}
            </button>
          </div>
          <p className="mt-1.5 text-xs text-muted-foreground">
            It will prompt for the key above, so the key never enters your shell
            history.
          </p>
        </div>

        <label className="mt-4 flex cursor-pointer items-start gap-2.5 text-sm">
          <Checkbox
            checked={acknowledged}
            onCheckedChange={(v) => setAcknowledged(v === true)}
            className="mt-0.5"
          />
          <span>I have stored this key somewhere safe.</span>
        </label>
      </div>

      <DialogFooter>
        <Button variant="default" disabled={!acknowledged} onClick={onDone}>
          Done
        </Button>
      </DialogFooter>
    </>
  );
}
