---
name: raqeebah-design
description: The design system for the Raqeebah website — palette, typefaces, layout, motion budget, the console's invariants, and voice. Load this before adding or changing any UI in website/, so new work matches what is already there instead of drifting into generic defaults.
---

# Raqeebah website design system

A kinetic editorial poster. Built from 3px rules and solid blocks — never
hairlines. Stark ground, near-black ink, one flood colour: ultramarine. No
gradients, no shadows, no border radius.

## The idea

**One object, three verbs.** The page has a single interactive thing — a live
log table (`src/components/Console.tsx`) — and everything happens to that same
table:

- **live** — rows arrive and tail off the top. The `source` column shows which
  of the three collection points delivered each line.
- **search** — filters those same rows.
- **alter / redact** — breaks or preserves that same chain.

A visitor learns one grammar and is done. Guard this hard: four demos and
fifteen controls is what this replaced, and the page was unreadable.
**Do not add a second interactive surface.** If a capability needs
demonstrating, express it through the console or leave it to static copy.

## Colour and theming

Tokens live in `src/app/globals.css` on `:root`, exposed to Tailwind as
`bg-paper`, `text-ink`, `bg-flood`, `border-rule`, `text-muted`.

| Token | Light | Dark |
| --- | --- | --- |
| `paper` | `#f4f4f2` | `#0b0b0c` |
| `ink` | `#0b0b0c` | `#f4f4f2` |
| `flood` | `#1f23db` | `#4a4eff` |
| `rule` | `#c9c9c4` | `#2a2a2e` |
| `muted` | `#5e5e5c` | `#9a9a97` |

Dark applies from `prefers-color-scheme` **or** an explicit `data-theme` on
`<html>`, and the explicit choice wins in both directions:

```css
:root { /* light */ }
@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) { /* dark */ } }
:root[data-theme="dark"] { /* dark */ }
```

`src/components/ThemeToggle.tsx` writes that attribute and `localStorage`. It
reads the current theme through `useSyncExternalStore`, not an effect — an
effect trips `react-hooks/set-state-in-effect`, and the store is genuinely
external. **The no-flash guarantee comes from the inline script in the root
layout's `<head>`**, which restores the saved theme before first paint. Never
move that into a component.

**The contrast rule, enforced:** small text NEVER takes the flood as a
foreground colour — it reaches only 3.58:1 on the dark ground. Flood carries
small text the other way round, knocked out of a flood block (`.rq-plate-tab`,
`.rq-btn[aria-pressed="true"]`), which clears 4.96:1 in both schemes.
Otherwise flood stays on rules, marks and large type. Check contrast under
**both forced themes**, not just the emulated system one.

`.rq-badge` is the ink knockout for marks such as `internal` or `experimental`,
and it is ink rather than flood on purpose: the flood already means "this
section" and "you are here", and a third meaning would dilute both. `Aside`
puts the flood on a left rule and leaves its text ink, which is the same rule
seen from the other side.

## Structure

- **One straight column** — on the poster. The grid was once asymmetric, with
  offset spans and a plate bleeding past the container; it was straightened. The
  poster is carried by type, rules and the flood, not by the grid. Do not
  reintroduce offsets or bleeds — they were also the main horizontal-scroll
  risk.
- **The docs are the one scoped exception.** `/docs/*` is two columns at `lg`
  and above: a ruled navigation column and the article. That is not an offset
  and not a bleed — both columns start at the container edge, and below `lg` it
  collapses to the same single column as everything else. The nav is a
  server-rendered `<nav>` of `next/link` anchors: no disclosure widget, no
  client state, nothing that would make it a second interactive surface. It is
  deliberately **not sticky** — a sticky grid item cannot stretch, so the
  column rule would stop at the nav's own height instead of running the row.
  **Exactly one flood block lives in that column, and it is the current page**
  (`.rq-nav-item[aria-current="page"]`); group labels stay muted, because two
  flood blocks in a column read as two section tabs and compete with the
  article's own.
- Only the console gets a full `Plate` (`src/components/Plate.tsx`) — a 3px
  frame with its name knocked out of a flood tab straddling the top rule. It is
  the one interactive thing, and the frame is what marks it as such.
- Every other section wears a flood `SectionTab` so the page keeps one language.
- Sections are **named, never numbered**. Getting started is the single
  numbered sequence on the page; keep its heading's count in sync with the
  number of steps.

## Type

`src/app/layout.tsx` loads all three faces: **Anybody** (display), **Archivo**
(body), **Spline Sans Mono** (data). Anybody carries a `wdth` axis, which is
the only reason the kinetic headline works.

`.rq-mega` sits at `wdth 100` so warping to 145 never pushes the line past the
container, and it is `white-space: nowrap` — a headline broken mid-word reads
as a bug, not a poster.

**The specificity trap, and it is worse than specificity:** `.rq-*` classes set
`font-size`, and several set `color`, `display` or `border`. They are written
outside any cascade layer, while Tailwind v4 emits every utility *inside* one —
and an unlayered rule beats a layered one **whatever the specificity**. So it is
not only `text-sm` and `text-ink` that lose silently; `first:border-t-0` loses
too, despite carrying a pseudo-class the plain rule does not have.

The failure mode this produces is the nasty one: a *partial* override. The docs
`Section` once carried `first:border-t-0 first:pt-0` against `.rq-rule`. The
`border-t-0` lost and the `pt-0` won — because padding had no unlayered rival —
so the first section on every page rendered its rule welded to the heading with
the gap stripped out. Half an override looks like a spacing bug and reads like
nothing at all.

Pick the right class; do not layer. To cancel an `.rq-*` declaration, remove the
class rather than fighting it with a utility.

## Motion budget

Exactly three things move:

1. The headline responds to the pointer (`KineticHeadline.tsx`).
2. The console appends a row every 1800ms.
3. Controls change state.

No scroll reveals, no parallax, no tilt. The stream stops when scrolled
off-screen (`IntersectionObserver`), when paused, while a tamper is held, and
under reduced motion — where the table renders **already populated**, because a
console that has been running has history on it. `prefers-reduced-motion` also
pins the headline axis.

## The console — `src/components/Console.tsx`

Three invariants. The first was broken once already, and it is the one a future
edit is most likely to break again.

1. **A row's hash is written once, at arrival, from the head at that moment, and
   is never recomputed.** That is what append-only means. Chaining over a
   *window* instead restarts from a new genesis whenever the window slides, so
   every hash silently changes — the opposite of the thing the page claims.
   Only tampering recomputes, and only *forward* from the altered row; rows
   above it still verify because nothing about them changed.

   **The register never drops a row**, which is what makes this safe. It fills
   from 8 to all 36 seeded events and stops; the scroll box is a viewport, not
   a buffer. Do not reintroduce a `slice()` — dropping rows is what made a line
   you had just watched arrive unfindable by search, and it is the reason this
   invariant was delicate. Replay clears everything and rebuilds from genesis,
   which is a new register rather than an append.
2. **Searching filters the view and nothing else.** The chain is a property of
   the record, not of your query, so the status line must not move when you
   type.
3. **Tampering pauses the stream, and the target is always a visible row.**
   Otherwise the altered row tails off the top, or sits outside the filter, and
   you get a "chain broken" status with no visible cause.

   This used to be enforced by clearing the search on tamper. It is now
   enforced by *choosing* the target from the filtered rows — same guarantee,
   and the reader keeps their search. **Do not reinstate query-clearing.**

   A filter is not the only way to hide the target: with 36 rows in an 8-row
   viewport it can simply be scrolled out of sight. So tampering also
   `scrollIntoView`s the affected row. Both routes have to stay closed.

Other decisions worth keeping:

- The table spans the full width of its plate. It was once capped and sized to
  content, which left it visibly squeezed inside an otherwise wide frame.
- **The table is `border-separate`, not `border-collapse`, and the row hairlines
  sit on the cells rather than the `<tr>`.** This is not a style preference: in
  the collapsed model a sticky header leaves its borders behind, and in the
  separate model `<tr>` borders are never painted at all. "Tidying" either half
  of that back silently loses the header's rule or every row separator.
- Below `sm` the `source` column is hidden and `seq`/`chain` tighten, which is
  what keeps the chain column on screen at 375px. The chain is the point of the
  demo; never let it fall off the right edge.
- The live control reports **actual** streaming state and is disabled while a
  tamper holds it — reset is the way back.
- **Any row can be tampered with, and the reader may pick which.** Each row's
  `seq` cell holds a native radio (`name="rq-target"`, styled `.rq-pick`). A
  native radio group is **one** tab stop with arrow-key movement — do not
  replace it with per-row buttons, which would add eight. With nothing picked
  the target is the middle of the *visible* rows; picking pauses the feed so the
  row stays put; a pick whose row leaves the visible set is derived back to
  null rather than cleared by an effect.
- The status line must stay true for **any** target: the break can now be the
  last row, so it counts the failing rows rather than assuming there are rows
  below it, and it reports how many are hidden when a search conceals part of
  the damage.
- A break is shown by form: the flood rule down the chain column stops, the
  hash goes struck-through, and the row drops to muted.

Seed data is in `src/lib/events.ts` and is **fixed and deterministic**. No
`Math.random()`, no `Date.now()` during render — both desync server and client.
Salts derive from the sequence number for the same reason. Hashing is real
SHA-256 in `src/lib/chain.ts`; if the schema changes, change this to match
rather than faking a result.

## Voice and accuracy

Plain verbs, sentence case, no filler. Buttons say what happens — "Send
message" produces "Message sent." Errors state what went wrong and what to do,
without apologising.

Do not antagonise the reader. The motto was once "kept where you can't quietly
edit it", which read as an accusation; it is now "kept complete and provably
unchanged". Lead on reliability and tamper-evidence, not on suspicion.

Every technical claim must trace to the parent repo's `README.md` or
`crates/server/migrations/`. Two facts that are easy to get wrong:

- **The CLI is client-side.** `raqeebah run` / `raqeebah watch` sit alongside
  your code. Server setup is a release binary — `raqeebah-server`, published for
  x86-64 and ARM64 Linux with the schema inside the archive — or
  `cargo build --release`, plus `DATABASE_URL` (or `--database-url`) and the
  schema from `crates/server/migrations/`; the server does **not** run
  migrations itself.
- The server binds `0.0.0.0:3000`, hardcoded.

The name is left untranslated — no Arabic script, no gloss.

## Checks that matter here

Beyond the usual build and lint:

- Zero horizontal scroll at 1440 / 768 / 375, both schemes.
- The console drivable by keyboard alone, with a visible focus ring on every
  stop. There are ~17, exactly one of which is the row radio group; if that
  climbs a lot, the page is growing controls again.
- Reduced motion: table populated and static, everything still operable.
- Theme toggle: switches both ways, persists across reload, follows the system
  when nothing is stored, and no flash on load.
- The three console invariants above.
