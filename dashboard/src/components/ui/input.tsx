import * as React from "react";

import { cn } from "@/lib/utils";

function Input({ className, type, ...props }: React.ComponentProps<"input">) {
  return (
    <input
      type={type}
      data-slot="input"
      className={cn(
        "flex h-9 w-full border border-rule bg-paper px-2.5 py-1 text-sm text-ink transition-colors outline-none",
        "placeholder:text-muted-foreground hover:border-ink focus-visible:border-flood",
        "disabled:cursor-not-allowed disabled:opacity-40",
        "aria-invalid:border-danger",
        "file:h-7 file:border-0 file:bg-transparent file:text-sm file:font-medium",
        className,
      )}
      {...props}
    />
  );
}

function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
  return (
    <textarea
      data-slot="textarea"
      className={cn(
        "flex w-full border border-rule bg-paper px-2.5 py-1.5 text-sm text-ink transition-colors outline-none",
        "placeholder:text-muted-foreground hover:border-ink focus-visible:border-flood",
        "disabled:cursor-not-allowed disabled:opacity-40",
        "aria-invalid:border-danger",
        className,
      )}
      {...props}
    />
  );
}

export { Input, Textarea };
