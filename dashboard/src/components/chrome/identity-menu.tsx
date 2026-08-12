"use client";

import { LogOutIcon, UserIcon } from "lucide-react";

import { logout } from "@/actions/auth";
import { Badge } from "@/components/ui/badge";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { Role } from "@/lib/api/types";

export function IdentityMenu({ email, role }: { email: string; role: Role }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`Signed in as ${email}`}
        className="inline-flex size-7 items-center justify-center border border-transparent text-muted-foreground transition-colors outline-none hover:border-rule hover:text-ink data-[state=open]:border-rule data-[state=open]:text-ink"
      >
        <UserIcon className="size-3.5" aria-hidden />
      </DropdownMenuTrigger>

      <DropdownMenuContent align="end" className="w-60">
        <DropdownMenuLabel className="font-normal">
          <span className="block truncate text-sm">{email}</span>
          <Badge
            variant={role === "superadmin" ? "ink" : "neutral"}
            className="mt-1.5"
          >
            {role}
          </Badge>
        </DropdownMenuLabel>

        <DropdownMenuSeparator />

        <DropdownMenuItem
          onSelect={(event) => {
            // The action is called directly rather than through a nested
            // form: Radix closes the menu on select, and that unmounts the
            // form before its submit event fires, so the click silently does
            // nothing.
            event.preventDefault();
            void logout();
          }}
        >
          <LogOutIcon aria-hidden />
          Sign out
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
