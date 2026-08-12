import * as React from "react";
import { Slot } from "radix-ui";
import { cva, type VariantProps } from "class-variance-authority";

import { cn } from "@/lib/utils";

/**
 * Buttons carry the design language through form, not typography: square
 * corners, a visible border, a flat fill. The type stays sentence-case sans so
 * a dialog full of actions reads calmly — the uppercase mono voice is reserved
 * for labels and status, where it marks machine-generated values rather than
 * shouting at the reader.
 *
 * `outline` inverts on hover (border colour floods the fill), which is the
 * website's control grammar at hairline weight.
 */
const buttonVariants = cva(
  "inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap border font-medium outline-none transition-colors disabled:pointer-events-none disabled:opacity-40 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
  {
    variants: {
      variant: {
        default:
          "border-flood bg-flood text-on-flood hover:bg-transparent hover:text-flood",
        outline:
          "border-ink bg-transparent text-ink hover:bg-ink hover:text-paper",
        subtle:
          "border-rule bg-transparent text-ink hover:border-ink hover:bg-surface",
        ghost:
          "border-transparent bg-transparent text-ink hover:bg-surface",
        danger:
          "border-danger bg-transparent text-danger hover:bg-danger hover:text-on-danger",
        link: "border-transparent bg-transparent text-ink underline decoration-flood decoration-2 underline-offset-4 hover:text-flood",
      },
      size: {
        sm: "h-7 px-2 text-xs",
        default: "h-9 px-3 text-sm",
        lg: "h-10 px-4 text-sm",
        icon: "size-9",
        "icon-sm": "size-7",
      },
    },
    defaultVariants: { variant: "subtle", size: "default" },
  },
);

function Button({
  className,
  variant,
  size,
  asChild = false,
  ...props
}: React.ComponentProps<"button"> &
  VariantProps<typeof buttonVariants> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "button";
  return (
    <Comp
      data-slot="button"
      className={cn(buttonVariants({ variant, size, className }))}
      {...props}
    />
  );
}

export { Button, buttonVariants };
