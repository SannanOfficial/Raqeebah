"use client";

import { SearchIcon, XIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useFilterUrl } from "@/lib/query/use-filter-url";
import { shortId } from "@/lib/format";

/**
 * The two ways in: a phrase, or an event you already have.
 *
 * They are mutually exclusive on the wire, so choosing one clears the other
 * rather than leaving a stale key on the URL that the server would reject.
 */
export function SimilarSearch({
  projectId,
  text,
  seedId,
}: {
  projectId: string;
  text: string;
  seedId: string | null;
}) {
  const { apply, pending } = useFilterUrl();
  const [draft, setDraft] = useState(text);

  return (
    <section className="border border-rule p-3">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          apply({ text: draft || undefined, like: undefined });
        }}
        className="flex flex-wrap items-center gap-2"
      >
        <div className="relative min-w-0 flex-1">
          <SearchIcon
            className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground"
            aria-hidden
          />
          <Input
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="Describe what you are looking for"
            className="pl-7"
            aria-label="Search by meaning"
          />
        </div>
        <Button type="submit" variant="outline" disabled={pending}>
          Search
        </Button>
      </form>

      {seedId ? (
        <p className="rq-label mt-3 flex items-center gap-2 text-[0.625rem] text-muted-foreground">
          <span>Comparing against event</span>
          <span className="rq-data">{shortId(seedId)}</span>
          <button
            type="button"
            onClick={() => apply({ like: undefined })}
            className="inline-flex items-center gap-1 underline underline-offset-2"
          >
            <XIcon className="size-3" aria-hidden />
            clear
          </button>
        </p>
      ) : null}

      <p className="mt-2 text-xs text-muted-foreground">
        Only events recorded since similarity search was enabled on this server
        can be found, and redacted events are never included.
      </p>

      <input type="hidden" value={projectId} readOnly />
    </section>
  );
}
