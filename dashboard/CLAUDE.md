@AGENTS.md

# The Raqeebah dashboard

The interface to the Raqeebah server in `crates/server/`. Sign in, read the
event register, inspect runs, manage services and users, and verify the hash
chains.

**Before changing any UI here, load the `raqeebah-dashboard-design` skill**
(`.claude/skills/raqeebah-dashboard-design/SKILL.md`). It holds the palette
with measured contrast, why the theme is a cookie rather than an inline script,
the type roles and the specificity trap, the BFF data layer and its two error
shapes, the shadcn re-theming decisions, and the handful of Next 16 / React 19
traps this app has already hit and fixed.

## Running it

```bash
npm run dev      # port 3001 — the Rust server hardcodes 3000
```

It needs the Rust server up, and `RQ_API_URL` if that is not on
`http://127.0.0.1:3000`. See `.env.example`.

## Stack facts that differ from older Next.js

- **Next.js 16.3**, App Router, Turbopack by default — no `--turbopack` flag.
- **`middleware.ts` is now `proxy.ts`**, at `src/proxy.ts`, exporting `proxy`.
  Its runtime is `nodejs` and cannot be configured.
- **`cookies()` is async** and the synchronous shim is gone. Server Components
  may read cookies but **cannot set them** — only Server Actions and Route
  Handlers can.
- **Fetch is uncached by default**, which is what this app wants. `refresh()`
  from `next/cache` is the post-mutation primitive, not `revalidatePath` —
  there is no server cache, only an RSC payload to refetch.
- **Server Actions dispatch one at a time per client**, so pagination is a
  Route Handler.
- **Tailwind v4** via `@tailwindcss/postcss`. There is no `tailwind.config.js`;
  tokens live in `src/app/globals.css`.
- `PageProps<'/p/[projectId]/events'>` and `LayoutProps<'/'>` are generated
  globals, not imports. Run `npx next typegen` after adding a route.
- Read `node_modules/next/dist/docs/` before writing Next-specific code, per
  AGENTS.md above.

## Content rules

Every claim about what the system does must trace to `crates/server/`. This is
an audit tool: the copy around redaction, verification and timestamps describes
real guarantees, and overstating one is a defect rather than a wording choice.
The skill lists the seven rules that must not be broken.

## Checks

```bash
npm run check    # eslint + tsc + design invariants
npm run build    # catches things dev does not, e.g. invalid "use server" exports
```
