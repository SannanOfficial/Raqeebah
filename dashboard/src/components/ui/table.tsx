import * as React from "react";

import { cn } from "@/lib/utils";

/**
 * `border-separate` with the hairlines on the *cells*, never on the `<tr>`.
 *
 * This is not a style preference. In the collapsed model a sticky header
 * leaves its borders behind when it scrolls; in the separate model `<tr>`
 * borders are never painted at all. Moving either half back loses the header's
 * rule or every row separator, and the loss is silent.
 */
function Table({ className, ...props }: React.ComponentProps<"table">) {
  return (
    <table
      data-slot="table"
      className={cn(
        "w-full border-separate border-spacing-0 text-left text-sm",
        className,
      )}
      {...props}
    />
  );
}

function TableHeader({ className, ...props }: React.ComponentProps<"thead">) {
  return <thead data-slot="table-header" className={className} {...props} />;
}

function TableBody({ className, ...props }: React.ComponentProps<"tbody">) {
  return <tbody data-slot="table-body" className={className} {...props} />;
}

function TableRow({ className, ...props }: React.ComponentProps<"tr">) {
  return (
    <tr
      data-slot="table-row"
      className={cn("transition-colors", className)}
      {...props}
    />
  );
}

function TableHead({ className, ...props }: React.ComponentProps<"th">) {
  return (
    <th
      data-slot="table-head"
      className={cn(
        "rq-label sticky top-0 z-10 border-b border-rule bg-surface px-3 py-2 text-[0.625rem] font-medium text-muted-foreground",
        className,
      )}
      {...props}
    />
  );
}

function TableCell({ className, ...props }: React.ComponentProps<"td">) {
  return (
    <td
      data-slot="table-cell"
      className={cn("border-b border-rule px-3 py-2 align-top", className)}
      {...props}
    />
  );
}

export { Table, TableHeader, TableBody, TableRow, TableHead, TableCell };
