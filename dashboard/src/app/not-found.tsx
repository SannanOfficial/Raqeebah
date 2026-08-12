import Link from "next/link";

export default function NotFound() {
  return (
    <main className="mx-auto w-full max-w-2xl px-4 py-16">
      <div className="border-l-2 border-flood pl-4">
        <p className="rq-label text-[0.625rem] text-muted-foreground">404</p>
        <h1 className="mt-1 text-lg font-semibold">Not found</h1>
        <p className="mt-1.5 text-sm text-muted-foreground">
          This does not exist, or it does and your role does not reach it. The
          server does not distinguish the two, so that a project you cannot see
          stays invisible rather than merely locked.
        </p>
        <Link
          href="/projects"
          className="mt-4 inline-block text-sm underline decoration-flood decoration-2 underline-offset-4 hover:text-flood"
        >
          Back to projects
        </Link>
      </div>
    </main>
  );
}
