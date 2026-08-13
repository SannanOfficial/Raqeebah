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

Plus seven that **do not flip** — see "The terminal" below.

Two rules, both load-bearing:

- **`flood` is never a small-text foreground.** 3.6:1 on the dark ground, and
  only 3.3:1 on dark `surface`. It carries rules, marks, large type, focus
  rings and filled blocks. The active nav tab is a flood *underline* with `ink`
  text — colouring the label would make the selected item the hardest to read.
- **`danger` and `success` clear 4.5:1 in both schemes**, because unlike flood
  they *are* used as small text. They appear on marks, dots and labels only,
  never as large fills, and always beside the status word, so nothing is
  encoded by colour alone.

**`on-flood` is fixed near-white in both schemes, and it has to be.** Using
`var(--rq-paper)` as a knockout colour inverts it to near-black in dark mode:
`#0b0b0c` on `#4a4eff` is **3.58:1**, under AA for small text. The 4.96:1
usually cited for that pairing is the ratio for near-*white* on flood — right
intent, wrong token. Do not reintroduce `var(--rq-paper)` here.

### The terminal — the one surface that does not follow the theme

`p/[projectId]/runs/[runId]` and `p/[projectId]/services/[serviceId]` render
`event-terminal.tsx`: a two-column grid whose right column is one black slab
holding nothing but what the service sent, with everything the dashboard knows
*about* each record — sent time, received time, receipt lag, line count — in a
gutter on the page's own ground to its left.

The `--rq-term-*` tokens are declared once, outside every scheme block, and
**never invert**. This is deliberate, and it is the thing most likely to be
"fixed" by someone tidying up:

- A terminal is dark because that is what a terminal is. A reader who chose
  light mode chose it for the interface around the output.
- The panel's whole claim is that what is on screen is what the service sent.
  Restyling it per theme undercuts that.

| Token | Value | On `#0a0a0b` |
| --- | --- | --- |
| `term-ground` | `#0a0a0b` | — |
| `term-text` | `#e6e6e3` | 15.8 |
| `term-dim` | `#8f8f93` | 6.1 |
| `term-danger` | `#ff8a7d` | 8.7 |
| `term-success` | `#5fd898` | 11.1 |
| `term-accent` | `#8ab4ff` | 9.5 |
| `term-hover` | `#161619` | — (text on it: 14.4) |

JetBrains Mono (OFL 1.1) is loaded for `.rq-terminal` **and nothing else**.
Spline Sans Mono is a table face, tuned to sit quietly beside sans columns;
the terminal is the one surface where a reader scans raw output for a long
stretch and telling `l` from `1` in a stack trace is the entire job. Ligatures
are off there: `!=` in a log line is two characters, and a font that draws it
as one glyph is editing the record.

Four things about the layout that are not free choices:

- **The two columns share grid rows**, so the gutter stays level with its
  record however far a line wraps. A record's times therefore appear **once**,
  against its first line — repeating them down a stack trace would assert that
  each line was a separate record.
- **A day change is its own grid row**, not a line inside the first record of
  that day. Inside the record it would push the times down and unalign them
  from the message.
- **Ordering is `(sender timestamp, sequence_number)`, sorted client-side.**
  The server orders by time and breaks ties on `gen_random_uuid()`, and a batch
  written in one transaction shares `created_at` *exactly* — so receipt order
  alone scrambles a stack trace. `sequence_number` is the chain's own order.
- **Hover is a `display: contents` wrapper carrying `group/row`.** The two cells
  are siblings, so ordinary `group-hover` cannot reach across them; a boxless
  wrapper is still their ancestor, so one `:hover` lights both without a React
  state update per pointer move on a five-hundred-row list. Never put a role,
  an `aria-*` or a semantic tag on that wrapper — `display: contents` strips
  those from the accessibility tree.

**Lifecycle events print nothing into the panel.** `init`/`success`/`failure`
carry no message, and a shell shows nothing when a process starts. The status
word goes in the gutter, on the `sent` line. A tombstoned event is the
exception and still shows a marker: it *did* print something, and a blank cell
would say the process was silent.

**Live records go into their own state and join the memo last.** The dedupe
takes the first occurrence of an id, so the server's copy wins over a pushed
one — which matters because the server's copy may be tombstoned, and a
`[content redacted]` row must never be overwritten by a record that was pushed
before the redaction. The existing sort and `atBottom` ref handle the rest, so
a live append follows the reader only when they are already at the bottom.

**Paging is an IntersectionObserver sentinel at the top of the scroller**, not a
button. The observer is rebuilt on every `[cursor, loading, error]` change — a
persistent one never re-fires after a prepend, because the sentinel was visible
before and after, so paging would stall at one page. `error` is in that
dependency list deliberately: without it a failed fetch re-arms instantly and
retries forever. A first page shorter than the container fires immediately and
that is required, not tolerated — a container that cannot scroll has no other
way to reach the page before it.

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

### Set filters — repeated keys, and the three places they get dropped

A categorical filter is a `SetFilter` (`lib/query/filters.ts`): a list of
values plus one mode. `?status=log&status=init` includes; `?status_not=log`
excludes. Separate parameter names rather than a mode flag, because a URL
pasted into an incident report should say what it means. The two are mutually
exclusive per filter — including two values already excludes everything else.

`encodeSetFilter(key, filter)` emits **both** keys, with the unused one
explicitly `undefined`. Emitting only the active side leaves the other behind
on a URL that already had it and applies both. The same function serves the
address bar and the API query; only the key differs (`service` vs
`service_id`).

Repeated params are dropped by anything that reaches for the singular API, and
each of these produced a filter that worked on page one and silently narrowed
on "load more":

- `client.ts` `buildUrl` must `searchParams.append`, never `set`.
- `app/api/events/route.ts` must read `params.getAll`, never `get`.
- `useFilterUrl().apply` must `delete` a key before appending, or the old
  values union with the new ones.

**The control keeps a local draft** (`MultiSelectFilter`). The filter is in the
URL, so the authoritative value only returns after a round trip; ticking four
boxes would otherwise mean four pauses where the box just clicked is still
empty. The draft resets when the *value* of the prop changes — compared by a
signature string, because the prop is parsed fresh on every render and
reference comparison would reset it constantly.

Server side, `routes/filters.rs` holds the shared helpers, and three details
each silently return the wrong rows: an empty vector must mean "no filter"
**after** stripping empty strings (`?status=` deserializes to `vec![""]`, and
`= ANY('{""}')` matches nothing); `NULL <> ALL(…)` is NULL rather than true, so
excluding one actor would hide every entry with no actor unless the null case
is spelled out; and include and exclude must normalise identically or they
disagree on `Alice@x.com`. `audit_log.actor_email` is the only nullable column
among them, and takes the literal token `none` to mean "no actor recorded".

### Receipt lag

`ReceiptLagPanel` reads `analytics.lag` — precomputed at ingest into
`event_rollups.lag_ms_*`, **never** `avg(created_at - timestamp)` over
`events`, which is a full scan.

Call it receipt lag, not clock drift. The gap contains network time and sender
batching as well as any clock error, so an SDK that buffers for ten seconds
reports ten seconds with a perfect clock. Naming a cause the number cannot
support is exactly the failure mode rule 5 below exists to prevent.

It is read on the **received** axis. On the sender axis an event is filed under
when the client *claims* it happened, so a badly skewed client files its lag
outside the window entirely and disappears — which is the client the panel
exists to find. Mean, min and max together, because a mean alone turns "one
service is four hours out" into "the fleet is four hours out".

`LiveRefresh` uses `router.refresh()` rather than a client refetch: it merges
the new RSC payload without discarding client state, so filter focus, scroll
position, expanded rows and appended pages all survive.

### The live stream

`GET /api/stream` is a Route Handler that forwards the session cookie to the
backend's `/live` and hands the body straight back. It never parses a frame —
the hop is transport, and that is what keeps the backend private.

**It is Server-Sent Events, and it has to be.** A Next Route Handler returns a
`Response` and cannot upgrade a connection, so a WebSocket cannot pass through
the BFF; the alternatives are exposing the Rust port to the browser or running
a custom Node server, and both give up something the BFF is there to protect.
`axum::response::sse` is in axum's default build, so the backend side costs no
feature flag.

Three rules the transport imposes:

- **`Cache-Control: no-transform` on the route**, not just `no-store`. A
  compressed event stream buffers, and a buffered event stream looks dead. Next
  gzips by default, so this is not theoretical. `X-Accel-Buffering: no` covers
  nginx, and a 2 KiB comment on connect covers Safari, which paints nothing
  until its first buffer fills.
- **`signal: request.signal` on the upstream fetch.** That single line is the
  whole teardown chain: closed tab → aborted request → closed socket → the
  backend drops the subscription and returns its seat. Without it every
  abandoned tab leaves one behind for good.
- **A non-200 is terminal for `EventSource`** and it will never retry. That is
  what stops a refused client hammering, so a refusal must be forwarded as a
  status, never as a stream that closes. The cost is that a 502 while the
  backend restarts is terminal too, which is why `use-event-stream.ts` carries
  its own backoff.

**What travels down it is decided at connect time, not inferred.** A subscriber
narrowed to a run or a service gets whole records and appends them; everything
else gets a count and calls `router.refresh()`. Deriving that from the
narrowing would be wrong for an events table filtered to one service, which
wants a refresh rather than a thousand appended rows.

**Reconnecting loses whatever arrived while it was down**, and the events
cursor runs backwards, so there is no "everything since X" query to ask. Both
`lagged` and `reconnected` therefore mean the same thing to a caller — refetch
— and the terminal's dedupe-by-id merges the result. For the same reason the
backend never sets an SSE `id:`: advertising a resume token it cannot honour
would be worse than not offering one.

## What the UI must never misstate

This is an audit tool. Everything below is a correctness rule, not a
preference.

**The reader is technical and already knows how hash chaining works.** Copy
never explains a mechanism. It explains behaviour that is not visible from the
screen — that an empty result and a stale filter look identical, that a 404 and
a permission failure are deliberately indistinguishable, that a key is shown
once. Everything else is cut.

1. **`message === null` does not mean redacted.** Lifecycle events
   (`init`/`success`/`failure`) legitimately carry no message. The `tombstoned`
   boolean is the only signal. Labelling a routine `init` as redacted would
   misdescribe the record.
2. **A tombstoned event keeps its sequence number and its place.** Never
   hidden, never filtered out — rendered as redacted, in position.
3. **An empty chain is not a verified chain.** Zero records verify trivially,
   so the verdict must not read as an assurance. `FindingsList` takes
   `recordsChecked` and says "nothing to verify" instead.
4. **Never present a partial aggregate as a total.** If a number is computed
   from the loaded page rather than the full window, say so.
5. **Neither timestamp may be presented as evidentiary.** Both are shown and
   labelled — "claimed by sender", "received by server" — so neither can be
   read as the other. The labels do the work; no sentence is needed.
6. **A confirmation states the consequence and its irreversibility.** Nothing
   more. It says what will be gone and that it cannot be undone; it does not
   explain salts, hashes or chains.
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
