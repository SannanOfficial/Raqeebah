"use client";

import { Button } from "@/components/ui/button";
import { ErrorPanel } from "@/components/data/error-panel";

export default function AppError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  // ApiClientError formats as "code: message", which is what reaches here.
  const [code, ...rest] = error.message.split(":");
  const message = rest.join(":").trim();

  return (
    <main className="mx-auto w-full max-w-2xl px-4 py-16">
      <ErrorPanel
        title="Something went wrong"
        code={code?.trim() || undefined}
        message={message || error.message}
        action={
          <Button variant="outline" size="sm" onClick={reset}>
            Try again
          </Button>
        }
      />
      {error.digest ? (
        <p className="rq-data mt-3 text-xs text-muted-foreground">
          digest {error.digest}
        </p>
      ) : null}
    </main>
  );
}
