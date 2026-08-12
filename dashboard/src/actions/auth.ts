"use server";

import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import type { Route } from "next";

import { SESSION_COOKIE } from "@/lib/api/client";
import { logout as logoutUpstream } from "@/lib/api/resources";
import type { LoginResponse } from "@/lib/api/types";

const BASE_URL = process.env.RQ_API_URL ?? "http://127.0.0.1:3000";

export interface LoginState {
  error?: string;
}

/** Only same-origin paths, so a crafted `?next=` cannot bounce the reader off-site. */
function safeNext(next: FormDataEntryValue | null): string {
  const value = typeof next === "string" ? next : "";
  return value.startsWith("/") && !value.startsWith("//") ? value : "/projects";
}

/**
 * Authenticates and issues the session cookie.
 *
 * The upstream `Set-Cookie` is not forwarded — the token is read out of it and
 * the cookie is re-minted here. That is deliberate: the server sets no
 * `Max-Age`, so its cookie expires when the browser closes even though the
 * session is valid for thirty days. Re-minting attaches the real lifetime from
 * `expires_at`, and lets `secure` follow this deployment rather than the
 * server's own flag.
 */
export async function login(
  _previous: LoginState,
  formData: FormData,
): Promise<LoginState> {
  const email = String(formData.get("email") ?? "").trim();
  const password = String(formData.get("password") ?? "");
  const next = safeNext(formData.get("next"));

  if (!email || !password) {
    return { error: "Enter your email and password." };
  }

  let response: Response;
  try {
    response = await fetch(new URL("/auth/login", BASE_URL), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ email, password }),
      cache: "no-store",
      signal: AbortSignal.timeout(10_000),
    });
  } catch {
    return {
      error: "Could not reach the Raqeebah server. Check that it is running.",
    };
  }

  if (!response.ok) {
    // The server answers identically for an unknown account and a wrong
    // password, so that a caller cannot discover which emails exist. Saying
    // more here would undo that.
    if (response.status === 401) {
      return { error: "That email and password do not match an account." };
    }
    return { error: "Sign in failed. Please try again." };
  }

  const body = (await response.json()) as LoginResponse;

  // getSetCookie() returns the headers un-merged. A plain get("set-cookie")
  // concatenates multiple cookies into one string and corrupts the value.
  const token = response.headers
    .getSetCookie()
    .map((cookie) => cookie.split(";", 1)[0])
    .find((pair) => pair.startsWith(`${SESSION_COOKIE}=`))
    ?.slice(SESSION_COOKIE.length + 1);

  if (!token) {
    return {
      error: "The server accepted the sign in but issued no session.",
    };
  }

  const maxAge = Math.max(
    0,
    Math.floor((Date.parse(body.expires_at) - Date.now()) / 1000),
  );

  const jar = await cookies();
  jar.set(SESSION_COOKIE, token, {
    httpOnly: true,
    sameSite: "lax",
    path: "/",
    secure: process.env.NODE_ENV === "production",
    maxAge,
  });

  // Outside any try: redirect signals by throwing, so catching would swallow it.
  // Cast because `next` is validated at runtime by safeNext, which typedRoutes
  // cannot see.
  redirect(next as Route);
}

/**
 * Ends the session at both ends.
 *
 * The upstream call matters: it deletes the session row, which is what
 * actually invalidates the token. Dropping only the local cookie would leave a
 * live session behind that anyone holding the token could still use.
 */
export async function logout(): Promise<void> {
  await logoutUpstream();

  const jar = await cookies();
  jar.delete(SESSION_COOKIE);

  redirect("/login");
}
