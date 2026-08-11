@AGENTS.md

# The Raqeebah website

The marketing and contact site for Raqeebah, the self-hosted log monitoring
platform in the parent repository. A single page at `/`, plus the contact
route. No docs section.

**Before changing any UI here, load the `raqeebah-design` skill**
(`.claude/skills/raqeebah-design/SKILL.md`). It holds the palette and theming,
the typefaces and where each is allowed, the layout and motion rules, the
dark-mode contrast limit on the flood colour, the console's three invariants,
and the CSS specificity trap that will otherwise cost you an hour.

An earlier editorial-register variant lived at `/` with the poster at `/v2`.
It has been deleted and the poster now owns `/`. Anything referring to
"variant a/b", a `v2` path or a `.v2-*` class is stale.

## Stack facts that differ from older Next.js

- **Next.js 16.3** with the App Router. Turbopack is the default for both
  `next dev` and `next build` — no `--turbopack` flag needed.
- **Tailwind CSS v4** via `@tailwindcss/postcss`. There is **no
  `tailwind.config.js`**; theme tokens live in `src/app/globals.css` inside
  `@theme inline`.
- Route props use the generated `LayoutProps<"/">` / `PageProps` globals.
- Read `node_modules/next/dist/docs/` before writing Next-specific code, per
  AGENTS.md above.

## Content rules

Every technical claim on the page must trace to the parent repo — `README.md`
or `crates/server/migrations/`. The product is described in present tense with
no development-status caveats; that was the author's decision. Do not invent
features, benchmarks, testimonials, or customer counts.

`src/lib/site.ts` holds the repo URL, contact email and author name. The GitHub
URL there is **inferred from the git author and needs confirming** — it is
marked with a TODO.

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
