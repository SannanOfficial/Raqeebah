"use client";

import { useState } from "react";

/**
 * Dialog open state that closes itself once an action reports success.
 *
 * The obvious shape — `useEffect(() => { if (ok) setOpen(false) })` — is wrong
 * twice over. It paints the dialog once more in its open state before closing,
 * and it trips `react-hooks/set-state-in-effect`, which exists because that
 * cascading render is a real cost rather than a style opinion.
 *
 * Adjusting state during render is what React documents for "reset state when
 * something changes": comparing against the previous value makes it run once
 * per transition, and React re-renders immediately without committing the
 * intermediate result.
 */
export function useDialogAction(ok: boolean | undefined) {
  const [open, setOpen] = useState(false);
  const [seen, setSeen] = useState(ok);

  if (ok !== seen) {
    setSeen(ok);
    if (ok) setOpen(false);
  }

  return { open, setOpen };
}
