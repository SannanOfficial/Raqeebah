"use client";

import { Label } from "@/components/ui/label";
import { NativeSelect } from "@/components/ui/native-select";
import { FilterChips, setFilterChip } from "@/components/data/filter-chips";
import { MultiSelectFilter } from "@/components/data/multi-select-filter";
import type { UserRecord } from "@/lib/api/types";
import {
  AUDIT_DEFAULT_RANGE,
  NO_ACTOR,
  RANGE_PRESETS,
  type AuditFilters,
} from "@/lib/query/filters";
import { useFilterUrl } from "@/lib/query/use-filter-url";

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
  "repair_audit_actors",
] as const;

const ACTOR_LABEL: Record<string, string> = {
  [NO_ACTOR]: "no actor recorded",
  cli: "host CLI",
};

export function AuditFiltersBar({
  filters,
  users,
}: {
  filters: AuditFilters;
  users: UserRecord[];
}) {
  const { apply, applySet, clear, clearAll } = useFilterUrl();

  /**
   * Accounts are only part of the vocabulary. `actor_email` is copied into the
   * entry at the time of the action and survives the account being deleted, so
   * the user list alone would hide exactly the actors an investigation cares
   * about — hence the typed entry as well.
   */
  const actorOptions = [
    { value: NO_ACTOR, label: ACTOR_LABEL[NO_ACTOR] },
    { value: "cli", label: ACTOR_LABEL.cli },
    ...users.map((user) => ({
      value: user.email,
      label: user.email,
      hint: user.role,
    })),
  ];

  return (
    <section className="border border-rule">
      <div className="flex flex-wrap items-end gap-2 p-2.5">
        <MultiSelectFilter
          className="w-60"
          label="Action"
          noun="action"
          emptyLabel="Any action"
          options={ACTIONS.map((value) => ({
            value,
            label: value.replace(/_/g, " "),
          }))}
          filter={filters.action}
          onChange={(next) => applySet("action", next)}
        />

        <MultiSelectFilter
          className="w-64"
          label="Actor"
          noun="actor"
          emptyLabel="Any actor"
          options={actorOptions}
          filter={filters.actor}
          onChange={(next) => applySet("actor", next)}
          allowCustom
          customPlaceholder="someone@example.com"
        />

        <div className="w-40">
          <Label htmlFor="range" className="rq-label text-[0.625rem]">
            Range
          </Label>
          <NativeSelect
            id="range"
            className="mt-1"
            value={filters.range}
            onChange={(e) => apply({ range: e.target.value })}
          >
            {Object.entries(RANGE_PRESETS).map(([key, preset]) => (
              <option key={key} value={key}>
                {preset.label}
              </option>
            ))}
          </NativeSelect>
        </div>
      </div>

      <FilterChips
        chips={[
          setFilterChip("action", filters.action, (v) => v.replace(/_/g, " ")),
          setFilterChip("actor", filters.actor, (v) => ACTOR_LABEL[v] ?? v),
          filters.range !== AUDIT_DEFAULT_RANGE && {
            key: "range",
            label: RANGE_PRESETS[filters.range].label,
          },
        ]}
        onClear={clear}
        onClearAll={clearAll}
      />
    </section>
  );
}
