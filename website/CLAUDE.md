@AGENTS.md

# The Raqeebah website

The public site for Raqeebah, the self-hosted log monitoring platform in the
parent repository. Two surfaces:

- **The poster** at `/`, plus the contact route. One page, one interactive
  thing, and the console is it.
- **The documentation** at `/docs/*`. Ten pages, all static, sharing a
  server-rendered sidebar.

The chrome is shared: `src/components/SiteHeader.tsx`, `SiteFooter.tsx` and
`Column.tsx`, with the prose primitives in `src/components/Prose.tsx`. The
landing page passes `homeHref="#top"` so its wordmark still scrolls rather than
navigating; everywhere else it links home.

**Before changing any UI here, load the `raqeebah-design` skill**
(`.claude/skills/raqeebah-design/SKILL.md`). It holds the palette and theming,
the typefaces and where each is allowed, the layout and motion rules, the
dark-mode contrast limit on the flood colour, the console's three invariants,
and the CSS specificity trap that will otherwise cost you an hour.

## Stack facts that differ from older Next.js

- **Next.js 16.3** with the App Router. Turbopack is the default for both
  `next dev` and `next build` — no `--turbopack` flag needed.
- **Tailwind CSS v4** via `@tailwindcss/postcss`. There is **no
  `tailwind.config.js`**; theme tokens live in `src/app/globals.css` inside
  `@theme inline`.
- Route props use the generated `LayoutProps<"/">` / `PageProps` globals.
- Read `node_modules/next/dist/docs/` before writing Next-specific code, per
  AGENTS.md above.

## Adding a documentation page

Everything about a page except its prose lives in `src/lib/docs.ts` — the slug,
the href, the sidebar label, the flood tab, the heading, the lede and the
metadata. Add a row there and a route under `src/app/docs/`, and the sidebar,
the page header and the `<title>` all follow. Nothing else needs keeping in
step.

The page renders `<DocsPage slug="…">`, which owns the two-column grid and the
nav. **The nav cannot live in `docs/layout.tsx`**: a server layout has no
pathname — `usePathname` is client-only and a layout's params reach only its own
segment — so it could not set `aria-current` without becoming a hydrated island.
The page knows its own slug, so it tells the nav.

Use `next/link` for every internal link, including inside prose.
`@next/next/no-html-link-for-pages` is an error under `core-web-vitals` and it
scans `src/app`. It skips `href={expression}`, so a data-driven `<a>` would pass
lint and still be wrong.

Reference rows use `Ref`, not `Term`. `Term`'s key column is `4.5rem`, which is
right for `cron` and a horizontal-scroll bug the moment it meets
`LOGIN_GLOBAL_ATTEMPTS_PER_SECOND`. Multi-line samples use `CodeBlock`, not
`Code` — `Code` prefixes a `$`. Any real `<table>` goes inside `Scroll`.

## Content rules

Every technical claim on the poster must trace to the parent repo — `README.md`
or `crates/server/migrations/`.

**The documentation may also trace to the source**: `crates/server/src/`,
`crates/cli/src/`, `crates/sdk/src/`, `crates/core/src/`, `sdks/node/src/` and
`sdks/python/src/`, because it describes flags, routes, an API and three SDKs
that exist nowhere else. The rule is not loosened, only widened — do not
describe behaviour you have not read. The two facts easiest to get wrong are
both stated explicitly on the pages where they matter: the CLI is client-side,
and the server binds `0.0.0.0:3000` hardcoded and does not apply its own
migrations.

The product is described in present tense with no development-status caveats.
Do not invent features, benchmarks, testimonials or customer counts.

`src/lib/site.ts` holds the repo URL, contact email and author name — one place
to correct any of them.

## Contact form

`src/components/ContactForm.tsx` posts to `src/app/api/contact/route.ts`, which
sends through Resend's HTTP API. It needs `RESEND_API_KEY` and
`CONTACT_TO_EMAIL` (see `.env.example`). With them unset it returns 503 and the
page falls back to the mailto link — never let it fail silently.

## Checks

```bash
npm run lint     # eslint, including react-hooks rules
npm run build    # type-checks under strict mode
```
