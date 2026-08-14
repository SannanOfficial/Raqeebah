import type { ReactNode } from "react";

/**
 * The measure, in one place.
 *
 * One straight column. The asymmetric offsets and the bleed are gone — the
 * poster is carried by type, rules and the flood, not by the grid, and the
 * offsets were also the main horizontal-scroll risk.
 */
export default function Column({ children }: { children: ReactNode }) {
  return (
    <div className="mx-auto w-full max-w-[72rem] px-4 sm:px-6 lg:px-10">
      {children}
    </div>
  );
}
