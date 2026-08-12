import * as React from "react";
import { ChevronDownIcon } from "lucide-react";

import { cn } from "@/lib/utils";

/**
 * A real `<select>`, used for filters in preference to the Radix one.
 *
 * Filters are plain single-choice lists of text, which is exactly what the
 * native control is for — and it brings keyboard behaviour, type-ahead and the
 * platform's own picker on touch devices for nothing. The Radix version earns
 * its weight only when options need rich content.
 */
function NativeSelect({
  className,
  children,
  ...props
}: React.ComponentProps<"select">) {
  return (
    <div className={cn("relative", className)}>
      <select
        data-slot="native-select"
        className={cn(
          "h-9 w-full appearance-none border border-rule bg-paper py-1 pr-7 pl-2.5 text-sm text-ink transition-colors outline-none",
          "hover:border-ink focus-visible:border-flood",
          "disabled:cursor-not-allowed disabled:opacity-40",
        )}
        {...props}
      >
        {children}
      </select>
      <ChevronDownIcon
        aria-hidden
        className="pointer-events-none absolute top-1/2 right-2 size-3.5 -translate-y-1/2 text-muted-foreground"
      />
    </div>
  );
}

export { NativeSelect };
