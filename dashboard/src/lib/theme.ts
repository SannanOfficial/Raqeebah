export type Theme = "light" | "dark";

export const THEME_COOKIE = "rq_theme";

export function isTheme(value: string | undefined | null): value is Theme {
  return value === "light" || value === "dark";
}

/**
 * The preference is a cookie rather than localStorage, so the server can read
 * it and render `data-theme` into the HTML it sends.
 *
 * The usual trick — an inline script in <head> that sets the attribute before
 * first paint — does not survive here: React reconciles the <html> element's
 * attributes during hydration and removes the one the script added, so the
 * page silently reverts to the system scheme. Rendering the attribute on the
 * server means React owns it, which is both flash-free and stable.
 *
 * It is not HttpOnly: the toggle has to read and write it from the client, and
 * a colour scheme is not a secret.
 */
export function readThemeCookie(): Theme | undefined {
  const match = document.cookie.match(
    new RegExp(`(?:^|;\\s*)${THEME_COOKIE}=(light|dark)`),
  );
  return isTheme(match?.[1]) ? match[1] : undefined;
}

export function writeThemeCookie(theme: Theme): void {
  const oneYear = 60 * 60 * 24 * 365;
  document.cookie = `${THEME_COOKIE}=${theme}; path=/; max-age=${oneYear}; samesite=lax`;
}
