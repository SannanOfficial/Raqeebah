import { NextResponse, type NextRequest } from "next/server";

const SESSION_COOKIE = "raqeebah_session";
const PUBLIC_PATHS = ["/login"];

/**
 * Redirects signed-out readers to /login before a page renders.
 *
 * This is a convenience, not a security boundary. It checks only that a cookie
 * is *present* — a revoked or expired session passes here and is caught by the
 * API client, which is where the real check lives. Calling the server from
 * here would run on every prefetch, which is exactly the cost this avoids.
 *
 * Note the filename: `middleware.ts` was renamed to `proxy.ts`, and the
 * exported function has to be named `proxy` to match.
 */
export function proxy(request: NextRequest) {
  const { pathname, search } = request.nextUrl;
  const hasSession = request.cookies.has(SESSION_COOKIE);
  const isPublic = PUBLIC_PATHS.some(
    (path) => pathname === path || pathname.startsWith(`${path}/`),
  );

  if (!hasSession && !isPublic) {
    const url = request.nextUrl.clone();
    url.pathname = "/login";
    url.search = "";
    url.searchParams.set("next", pathname + search);
    return NextResponse.redirect(url);
  }

  if (hasSession && isPublic) {
    return NextResponse.redirect(new URL("/projects", request.nextUrl));
  }

  return NextResponse.next();
}

export const config = {
  // Without a matcher this runs on every asset request too, and the redirect
  // would block CSS and JS from loading for a signed-out reader.
  matcher: ["/((?!api|_next/static|_next/image|favicon.ico).*)"],
};
