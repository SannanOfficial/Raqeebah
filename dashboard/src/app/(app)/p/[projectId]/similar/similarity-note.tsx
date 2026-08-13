"use client";

import { InfoIcon } from "lucide-react";

import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";

/**
 * What a reader cannot work out from the results themselves.
 *
 * Three facts, and only the ones that change how the list should be read. The
 * middle one is the load-bearing one: the query orders by distance with a
 * `LIMIT` and no threshold, so the nearest events are *always* returned. An
 * empty list means nothing has been embedded, never "nothing was close enough",
 * and a reader who assumes a cutoff will read a weak match as a strong one.
 *
 * It sits behind an icon rather than in a paragraph under the heading because
 * it is reference, not introduction — needed once, not on every visit.
 *
 * `TooltipProvider` is local rather than in the root layout: this is the only
 * tooltip in the app, and a provider at the root would be infrastructure added
 * for one caller.
 */
export function SimilarityNote() {
  return (
    <TooltipProvider>
      <Tooltip>
        <TooltipTrigger asChild>
          <button
            type="button"
            aria-label="How similarity search works"
            className="text-muted-foreground transition-colors hover:text-ink focus-visible:ring-2 focus-visible:ring-flood focus-visible:outline-none"
          >
            <InfoIcon className="size-3.5" aria-hidden />
          </button>
        </TooltipTrigger>
        <TooltipContent side="right" sideOffset={6} className="max-w-xs">
          <p>Results come from vector similarity — meaning, not words.</p>
          <p className="mt-1.5">
            Every embedded event has some distance from your query, so the
            nearest are always returned. There is no &ldquo;no match&rdquo;.
          </p>
          <p className="mt-1.5">
            The number beside each result is that distance: 0 is identical,
            larger is further away.
          </p>
        </TooltipContent>
      </Tooltip>
    </TooltipProvider>
  );
}
