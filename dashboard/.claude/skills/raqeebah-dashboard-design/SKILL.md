---
name: raqeebah-dashboard-design
description: The design system and architecture of the Raqeebah dashboard — palette with measured contrast, the theming mechanism, type roles, the BFF data layer, and the traps in Next 16 / React 19 / shadcn that this app has already hit. Load this before adding or changing any UI in dashboard/, so new work matches what is there instead of re-discovering the same failures.
---

# Raqeebah dashboard

A dense register you interrogate. Hairlines, square corners, mono for anything
the machine produced. Quiet enough to read for hours.

It descends from the marketing site in `website/` and shares its palette and
theming, but **it is not the same object**. That site is a kinetic editorial
poster: 3px rules, solid blocks, a `wdth`-axis display face driving a headline.
None of that survives contact with a hundred-row table. What carries over is
the colour and the type discipline; the weight does not.

## Palette

Eleven tokens in `src/app/globals.css`. Five are the website's, verbatim. The
rest exist because a dense tool needs a surface to separate rows from ground,
and needs to say "this failed" in a way a reader can scan.

| Token | Light | Dark | Role |
| --- | --- | --- | --- |
| `paper` | `#f4f4f2` | `#0b0b0c` | page ground |
| `surface` | `#eceae7` | `#161618` | table header, row hover, input fill |
| `ink` | `#0b0b0c` | `#f4f4f2` | primary text — 17.9:1 |
| `muted-foreground` | `#5e5e5c` | `#9a9a97` | secondary text — 5.9 / 7.0 |
| `rule` | `#c9c9c4` | `#2a2a2e` | hairline borders |
| `flood` | `#1f23db` | `#4a4eff` | accent — 8.2 / **3.6** |
| `on-flood` | `#f4f4f2` | `#f4f4f2` | text knocked out of flood |
| `danger` | `#b3261e` | `#ff7a6d` | failure, findings, destructive — 5.9 / 7.7 |
| `success` | `#146c3f` | `#46c882` | verified — 5.9 / 9.2 |
| `chart-volume` | `#5e5e5c` | `#6a6a72` | de-emphasis fill, charts only |

Two rules, both load-bearing:

- **`flood` is never a small-text foreground.** 3.6:1 on the dark ground, and
  only 3.3:1 on dark `surface`. It carries rules, marks, large type, focus
  rings and filled blocks. The active nav tab is a flood *underline* with `ink`
  text — colouring the label would make the selected item the hardest to read.
- **`danger` and `success` clear 4.5:1 in both schemes**, because unlike flood
  they *are* used as small text. They appear on marks, dots and labels only,
  never as large fills, and always beside the status word, so nothing is
  encoded by colour alone.

**`on-flood` is fixed near-white in both schemes, and that is a bug fix.** The
website's `.rq-plate-tab` uses `color: var(--rq-paper)`, which inverts to
near-black in dark mode: `#0b0b0c` on `#4a4eff` is **3.58:1**, under AA for its
0.69rem text. The 4.96:1 its own skill cites is the ratio for near-*white* on
flood — right intent, wrong token. Do not reintroduce `var(--rq-paper)` as a
knockout colour. (`website/` still has this bug; fixing it there is a separate
job.)

### Theming — a cookie, not a script

`data-theme` is rendered **on the server** in `src/app/layout.tsx`, read from
the `rq_theme` cookie.

The familiar approach — an inline `<head>` script that sets the attribute
before first paint, which is what `website/` does — was tried here and **does
not work**. React reconciles the `<html>` element's attributes during
hydration and strips the one the script added, so a reader who chose light
silently gets the system scheme back on every load. It fails quietly: the
script is present in the HTML, the preference is in storage, and the page is
still the wrong colour. `suppressHydrationWarning` hides the warning without
fixing the cause.

Rendering the attribute server-side means React owns it. No script, no flash,
nothing for hydration to undo. `src/lib/theme.ts` holds the cookie helpers;
`ThemeToggle` writes the cookie, sets the attribute immediately for instant
feedback, and reads through `useSyncExternalStore`.

That hook has three rules and breaking any of them is subtle: client-only, a
`getServerSnapshot` that is a **constant** (it cannot read cookies or storage),
and a **referentially stable** snapshot or the render loops forever.

## Type

**Archivo** for the interface, **Spline Sans Mono** for data. The website's
third face, Anybody, is deliberately absent — it exists there only to drive a
`wdth`-axis headline, and a console has no headline.

Mono carries everything machine-generated: ids, hashes, sequence numbers,
timestamps, counts, status labels, and the uppercase letterspaced micro-labels
(`.rq-label`). That one choice is most of what makes this read as the same
product as the website without importing any of its weight.

**Do not port the website's `.rq-*` type scale.** Those classes set
`font-size` and `color` and are defined *after* the Tailwind import, so an
equal-specificity utility like `text-sm` loses to them silently — a shadcn
`<Button>` inside such a container would be invisibly overridden. The two
classes here (`.rq-label`, `.rq-data`) live in `@layer components`, which is
precisely what keeps utilities winning.

## shadcn/ui

`globals.css` is three layers: the `--rq-*` tokens as the source of truth;
shadcn's `--background`/`--primary`/`--border`/`--ring` names as **pure
aliases** of them; then `@theme inline` exposing both. Because layer two only
ever points at layer one, **dark mode needs no duplication there** — the rq
tokens flip and everything follows. Redefining a shadcn token inside a dark
block breaks that silently.

**The `muted` collision, already decided.** The website maps `muted` to a
foreground grey; shadcn means a background surface with `muted-foreground` as
the grey. They cannot both own the name, and **shadcn wins**, because vendored
components depend on it. So here `bg-muted` is a surface and grey text is
`text-muted-foreground`. Everything else keeps the Raqeebah vocabulary
(`bg-paper`, `bg-surface`, `text-ink`, `border-rule`, `text-danger`).

Vendoring is selective. Radix behaviour is worth having where accessibility is
genuinely hard — dialog, alert-dialog, dropdown-menu, select, popover,
tooltip, checkbox, label, sonner. The primitives are hand-written (button,
input, badge, table, separator, skeleton, native-select) because with radius
and shadows stripped there is little of shadcn's default left to keep, and a
hand-written control never fights a default.

Decoration is neutralised mechanically: every `--radius-*` and `--shadow-*` is
zeroed in `@theme inline`, so `rounded-md` and `shadow-lg` resolve to nothing
without editing a single component. What escapes that — `rounded-full`,
arbitrary values like `rounded-[4px]`, gradients — is caught by
`scripts/check-design-invariants.mjs`, which is in `npm run check`. Re-run it
after any `shadcn add`; the decoration comes back with the component.

### Traps that have already cost time here

- **A `<title>` inside SVG breaks hydration.** React treats `<title>` as
  hoistable document metadata, so using it for its SVG tooltip meaning throws a
  hydration mismatch. Use a real hover layer, as `volume-chart.tsx` does.
- **Dialog content is a CSS grid, and grid items default to `min-width: auto`.**
  One unbreakable string — an API key, a hash — stretches the whole dialog past
  its own `max-width` and pushes the footer outside the visible box. Both
  dialog components carry `[&>*]:min-w-0` for this; keep it.
- **A `"use server"` module may export only async functions.** A single
  exported constant makes the bundler drop *every* export in the file. Dev
  never notices; the production build fails with "the module has no exports at
  all". Shared limits live in `src/lib/constants.ts` for exactly this reason.
- **Radix `DropdownMenuItem` cancels a nested form submit**, because selecting
  closes the menu and unmounts the form before its submit fires. Call the
  action directly from `onSelect` with `preventDefault()` — see
  `identity-menu.tsx`, where sign-out silently did nothing until this changed.
- **`setState` in an effect is an ESLint error here**, not a style note. Use
  `useDialogAction` (adjusts state during render, the shape React documents for
  "reset when something changes") or `useSyncExternalStore` for anything backed
  by storage.

## Architecture

**The browser never talks to the Rust server.** Server Components fetch
server-to-server through `src/lib/api/client.ts`, forwarding the session
cookie; mutations are Server Actions. This is why there is no CORS layer in
Rust, why the session token never reaches client JavaScript, and why the Rust
server can bind `127.0.0.1` in production.

The dashboard runs on **port 3001**. Rust hardcodes 3000.

`src/lib/api/client.ts` is the only route to the backend, and therefore the
real authentication gate. Four things about it are not negotiable:

1. **Auth is not checked in a layout.** Under partial rendering a layout does
   not re-run on navigation, so the session would go unchecked across route
   changes, and a layout cannot stop the page beneath it rendering anyway.
   Because every read goes through the client, the check cannot be forgotten.
   `src/proxy.ts` (Next 16 renamed `middleware.ts` to this) only checks that a
   cookie is *present*, to kill the logged-out flicker — it proves nothing.
2. **Two error shapes.** Handlers return `{error, message}` JSON; axum
   *extractor* rejections — a missing query param, malformed JSON, a missing
   content type — return **plain text** with 400/422/415. Parsing blindly as
   JSON throws on exactly the requests a buggy client makes.
3. **Forward one cookie, by name.** `jar.toString()` would ship the theme
   preference and everything else to the backend.
4. **404 means two things and must keep meaning two things.** The server
   deliberately cannot distinguish "no such project" from "not yours", so
   neither does the UI. Rendering them differently would leak the shape of the
   deployment to a viewer.

Filters live in URL `searchParams`, so a filtered view is a shareable link.
**Cursors do not** — they are keyset and forward-only, so a pasted cursor is
meaningless to the recipient and goes stale. Page one renders server-side;
"load more" appends client-side through a Route Handler, **not** a Server
Action, because Next dispatches actions one at a time per client and the third
click would queue behind the first two.

Paging pins its upper bound on first use and dedupes by id. Without that,
keyset pagination over a live head repeats and skips rows as events arrive.

`LiveRefresh` uses `router.refresh()` rather than a client refetch: it merges
the new RSC payload without discarding client state, so filter focus, scroll
position, expanded rows and appended pages all survive.

## What the UI must never misstate

This is an audit tool. Everything below is a correctness rule, not a
preference.

1. **`message === null` does not mean redacted.** Lifecycle events
   (`init`/`success`/`failure`) legitimately carry no message. The `tombstoned`
   boolean is the only signal. Labelling a routine `init` as redacted would
   misdescribe the record.
2. **A tombstoned event keeps its sequence number and its place.** Never
   hidden, never filtered out — rendered as redacted, in position.
3. **An empty chain is not a verified chain.** Zero records verify trivially;
   reporting "chain intact, nothing has been removed" would be a vacuous truth
   dressed as an assurance. `FindingsList` takes `recordsChecked` and says
   "nothing to verify" instead.
4. **Never present a partial aggregate as a total.** If a number is computed
   from the loaded page rather than the full window, say so.
5. **Neither timestamp is evidentiary.** Both are shown and labelled — "claimed
   by sender" and "received by server" — because the sender's clock is
   untrusted and receipt time only bounds when the server learned of the event.
   Sequence and chain are what carry weight.
6. **Destructive copy states what actually happens.** Redaction destroys the
   message and its salt, keeps the chain verifiable, and is itself audited.
   That is exactly what the server does; do not soften or overstate it.
7. **Role checks in the UI decide what to *offer*, never what is *allowed*.**
   The server re-checks everything. Hiding a button prevents nothing.

## Charts

One chart, in `volume-chart.tsx`, as inline SVG — a single shape does not
justify a charting dependency, and hand-drawing keeps fills on the tokens so
both themes follow.

It is an **emphasis** chart (volume in grey, failures in danger), not a stack
by status, and that is forced rather than stylistic: stacking would put
`success` and `failure` adjacent, and those separate by only **ΔE 3.5 under
deuteranopia** — the two categories a reader most needs to tell apart would be
the two they cannot. Giving failures their own band encodes them by position,
which no colour vision deficiency affects. `chart-volume` exists because the
muted *text* grey separates from danger by only ΔE 5.8 in dark mode; the
re-stepped value reaches 14.4.

**Load the `dataviz` skill and run its `validate_palette.js` before adding any
chart.** The CVD collision above was invisible by eye and found by the script.

## Checks

```bash
npm run check    # eslint + tsc + design invariants
npm run build    # catches what dev does not — see the "use server" trap above
```

Beyond those: no horizontal scroll at 1440 / 768 / 375 outside designated
`overflow-x-auto` containers; theme persists across a **full reload**, not just
a soft navigation; contrast verified under **both forced themes**, not the
emulated system one; and every flow driven as all three roles, since viewer,
admin and superadmin see materially different pages.
