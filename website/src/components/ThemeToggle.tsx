"use client";

import { useSyncExternalStore } from "react";

type Theme = "light" | "dark";

const STORAGE_KEY = "theme";
/** Lets one toggle notify any other subscriber in the same document. */
const CHANGE_EVENT = "rq-theme-change";

function subscribe(onChange: () => void) {
  const query = window.matchMedia("(prefers-color-scheme: dark)");
  query.addEventListener("change", onChange);
  window.addEventListener(CHANGE_EVENT, onChange);
  // Fires when another tab changes the stored preference.
  window.addEventListener("storage", onChange);
  return () => {
    query.removeEventListener("change", onChange);
    window.removeEventListener(CHANGE_EVENT, onChange);
    window.removeEventListener("storage", onChange);
  };
}

/** The theme actually in force: an explicit choice, else the system. */
function getSnapshot(): Theme {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === "light" || stored === "dark") return stored;
  } catch {
    // Storage is unavailable; fall through to the system preference.
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

/** The server cannot know the reader's choice, so it commits to nothing. */
function getServerSnapshot(): Theme | null {
  return null;
}

/**
 * Switches the theme and remembers the choice.
 *
 * The saved value is applied before first paint by an inline script in the root
 * layout, so this never causes a flash. Until hydration it renders a neutral
 * label rather than guessing, which is what keeps the markup matching.
 */
export default function ThemeToggle() {
  const theme = useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
  const next: Theme = theme === "dark" ? "light" : "dark";

  function choose(value: Theme) {
    document.documentElement.setAttribute("data-theme", value);
    try {
      localStorage.setItem(STORAGE_KEY, value);
    } catch {
      // Private mode, or storage is full. The choice still applies to this page.
    }
    window.dispatchEvent(new Event(CHANGE_EVENT));
  }

  return (
    <button
      type="button"
      onClick={() => choose(next)}
      disabled={theme === null}
      aria-label={theme === null ? "Change theme" : `Switch to ${next} theme`}
      className="rq-btn flex items-center gap-2"
    >
      <span
        aria-hidden
        className="inline-block h-2.5 w-2.5"
        style={{
          border: "2px solid currentColor",
          backgroundColor: theme === "dark" ? "transparent" : "currentColor",
        }}
      />
      {theme ?? "theme"}
    </button>
  );
}
