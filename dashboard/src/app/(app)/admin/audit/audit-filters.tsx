"use client";

import { useTransition } from "react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import type { Route } from "next";

import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { FilterChips } from "@/components/data/filter-chips";

/**
 * The vocabulary the server writes, from its AuditAction enum.
 *
 * Listed rather than derived from the visible page, so filtering for an action
 * that has not happened yet returns an honest empty result instead of the
 * option being missing.
 */
const ACTIONS = [
  "login",
  "login_failed",
  "register_service",
  "revoke_service",
  "tombstone_event",
  "create_user",
  "delete_user",
  "update_role",
  "revoke_sessions",
  "grant_membership",
  "revoke_membership",
  "create_project",
  "reset_superadmin",
] as const;

export function AuditFiltersBar({
  action,
  actor,
}: {
  action?: string;
  actor?: string;
}) {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const [, startTransition] = useTransition();

  function apply(changes: Record<string, string | undefined>) {
    const next = new URLSearchParams(searchParams.toString());
    for (const [key, value] of Object.entries(changes)) {
      if (value === undefined || value === "") next.delete(key);
      else next.set(key, value);
    }
    startTransition(() => {
      router.replace(`${pathname}?${next.toString()}` as Route, {
        scroll: false,
      });
    });
  }

  return (
    <section className="border border-rule">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          const data = new FormData(event.currentTarget);
          apply({ actor: String(data.get("actor") ?? "").trim() || undefined });
        }}
        className="flex flex-wrap items-end gap-2 p-2.5"
      >
        <div className="w-56">
          <Label htmlFor="action" className="rq-label text-[0.625rem]">
            Action
          </Label>
          <NativeSelect
            id="action"
            className="mt-1"
            value={action ?? ""}
            onChange={(e) => apply({ action: e.target.value || undefined })}
          >
            <option value="">Any action</option>
            {ACTIONS.map((value) => (
              <option key={value} value={value}>
                {value.replace(/_/g, " ")}
              </option>
            ))}
          </NativeSelect>
        </div>

        <div className="min-w-56 flex-1">
          <Label htmlFor="actor" className="rq-label text-[0.625rem]">
            Actor
          </Label>
          <Input
            id="actor"
            name="actor"
            type="email"
            defaultValue={actor ?? ""}
            placeholder="admin@example.com"
            className="mt-1"
          />
        </div>

        <Button type="submit" variant="outline">
          Apply
        </Button>
      </form>

      <FilterChips
        chips={[
          action && { key: "action", label: action.replace(/_/g, " ") },
          actor && { key: "actor", label: actor },
        ]}
        onClear={(key) => apply({ [key]: undefined })}
        onClearAll={() =>
          startTransition(() =>
            router.replace(pathname as Route, { scroll: false }),
          )
        }
      />
    </section>
  );
}
