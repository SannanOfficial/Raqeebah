"use client";

import { useSyncExternalStore } from "react";
import { MoonIcon, SunIcon } from "lucide-react";

import {
  readThemeCookie,
  writeThemeCookie,
  type Theme,
} from "@/lib/theme";

/** Lets one toggle notify any other subscriber in the same document. */
const CHANGE_EVENT = "rq-theme-change";

function subscribe(onChange: () => void) {
  const query = window.matchMedia("(prefers-color-scheme: dark)");
  query.addEventListener("change", onChange);
  window.addEventListener(CHANGE_EVENT, onChange);
  return () => {
    query.removeEventListener("change", onChange);
    window.removeEventListener(CHANGE_EVENT, onChange);
  };
}

/** The theme actually in force: an explicit choice, else the system. */
function getSnapshot(): Theme {
  return (
    readThemeCookie() ??
    (window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light")
  );
}

/**
 * The server renders the attribute from the cookie, but it cannot know the
 * system preference of a reader who has never chosen — so this commits to
 * nothing and the button shows a neutral state for one paint.
 *
 * It must be a constant. Reading the cookie here would throw during SSR, and
 * returning a fresh value each call would loop forever.
 */
function getServerSnapshot(): Theme | null {
  return null;
}

export function ThemeToggle() {
  const theme = useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot);
  const next: Theme = theme === "dark" ? "light" : "dark";

  function choose(value: Theme) {
    // Applied to the DOM immediately so the switch is instant, and written to
    // the cookie so the next server render agrees rather than flashing back.
    document.documentElement.setAttribute("data-theme", value);
    writeThemeCookie(value);
    window.dispatchEvent(new Event(CHANGE_EVENT));
  }

  return (
    <button
      type="button"
      onClick={() => choose(next)}
      disabled={theme === null}
      aria-label={theme === null ? "Change theme" : `Switch to ${next} theme`}
      title={theme === null ? "Change theme" : `Switch to ${next} theme`}
      className="inline-flex size-7 items-center justify-center border border-transparent text-muted-foreground transition-colors hover:border-rule hover:text-ink"
    >
      {theme === "dark" ? (
        <MoonIcon className="size-3.5" aria-hidden />
      ) : (
        <SunIcon className="size-3.5" aria-hidden />
      )}
    </button>
  );
}
