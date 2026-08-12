import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";

import { cn } from "@/lib/utils";

/**
 * Uppercase letterspaced mono — the voice reserved for machine-generated
 * values. A badge is always a value the system produced (a status, a role, a
 * count), never prose.
 *
 * Status colours appear here as a border and a text colour, not as a fill.
 * `danger` and `success` both clear 4.5:1 as small text in either scheme,
 * which is why they may carry the label; `flood` may not, and so is only ever
 * used knocked out of a solid block.
 */
const badgeVariants = cva(
  "rq-label inline-flex w-fit shrink-0 items-center gap-1.5 border px-1.5 py-0.5 text-[0.6875rem] leading-none whitespace-nowrap [&>svg]:size-3",
  {
    variants: {
      variant: {
        neutral: "border-rule text-muted-foreground",
        ink: "border-ink text-ink",
        success: "border-success/50 text-success",
        danger: "border-danger/50 text-danger",
        flood: "border-flood bg-flood text-on-flood",
      },
    },
    defaultVariants: { variant: "neutral" },
  },
);

function Badge({
  className,
  variant,
  ...props
}: React.ComponentProps<"span"> & VariantProps<typeof badgeVariants>) {
  return (
    <span
      data-slot="badge"
      className={cn(badgeVariants({ variant }), className)}
      {...props}
    />
  );
}

export { Badge, badgeVariants };
