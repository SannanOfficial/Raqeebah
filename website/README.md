# raqeebah.syedsannan.com

The website for [Raqeebah](../README.md), the self-hosted log monitoring
platform in this repository. One landing page and a contact form.

## Running it

```bash
npm install
npm run dev      # http://localhost:3000
npm run build    # type-checks under strict mode
npm run lint
```

Next.js 16.3 (App Router, Turbopack by default), React 19, Tailwind CSS v4,
TypeScript.

## Contact form

`src/app/api/contact/route.ts` sends through Resend's HTTP API. Copy
`.env.example` to `.env.local` and fill in:

| Variable | Required | Notes |
| --- | --- | --- |
| `RESEND_API_KEY` | yes | from https://resend.com/api-keys |
| `CONTACT_TO_EMAIL` | yes | where submissions land |
| `CONTACT_FROM_EMAIL` | no | a sender verified on your Resend domain; defaults to `onboarding@resend.dev`, which only delivers to your own account |

Without the first two the route returns 503 and the page falls back to the
mailto link, rather than accepting a message and dropping it.

## Design

The design system is documented in
[`.claude/skills/raqeebah-design/SKILL.md`](.claude/skills/raqeebah-design/SKILL.md)
— palette and theming, typefaces, layout rules, motion budget, the console's
invariants, and voice. Read it before changing any UI, so the site stays one
thing.

Three notes for anyone editing this:

- Tailwind v4 has **no config file**. Theme tokens live in
  `src/app/globals.css` under `@theme inline`.
- The `.rq-*` classes set `font-size` and `color` and are defined after the
  Tailwind import, so utilities of equal specificity lose to them silently.
  Pick the right class instead of trying to override one.
- Dark mode is `prefers-color-scheme` plus an explicit `data-theme` override.
  The no-flash guarantee is an inline script in the root layout's `<head>` —
  do not move it into a component.

## To confirm

`src/lib/site.ts` holds the GitHub URL, which was inferred from the git author
rather than stated anywhere in the repo. Check it before deploying.
