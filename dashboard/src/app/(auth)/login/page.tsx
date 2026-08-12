import type { Metadata } from "next";

import { LoginForm } from "./login-form";
import { ThemeToggle } from "@/components/chrome/theme-toggle";

export const metadata: Metadata = { title: "Sign in" };

export default async function LoginPage({ searchParams }: PageProps<"/login">) {
  const params = await searchParams;
  const next = typeof params.next === "string" ? params.next : undefined;

  return (
    <main className="flex min-h-dvh flex-col">
      <div className="flex justify-end p-4">
        <ThemeToggle />
      </div>

      <div className="flex flex-1 items-center justify-center px-4 pb-24">
        <div className="w-full max-w-sm">
          <div className="mb-8 border-b border-rule pb-6">
            <p className="rq-label text-[0.625rem] text-flood">Raqeebah</p>
            <h1 className="mt-2 text-2xl font-semibold tracking-tight">
              Sign in
            </h1>
            <p className="mt-1.5 text-sm text-muted-foreground">
              The register for your services&rsquo; logs, job runs and
              administrative history.
            </p>
          </div>

          <LoginForm next={next} />
        </div>
      </div>
    </main>
  );
}
