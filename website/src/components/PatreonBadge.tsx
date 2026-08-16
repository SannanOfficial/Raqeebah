import { site } from "@/lib/site";

/* The Patreon logomark: a bar and a circle, both hanging from the same top
   line. Drawn inline rather than fetched as a badge image — the site ships no
   raster images, and it inherits `currentColor`, so the mark flips with the
   theme along with the text beside it. */
function PatreonMark() {
  return (
    <svg
      viewBox="0 0 24 24"
      width="12"
      height="12"
      fill="currentColor"
      aria-hidden
      className="mr-2 inline align-[-0.05em]"
    >
      <rect x="1.4" y="2.2" width="4.2" height="19.6" />
      <circle cx="15.2" cy="9.6" r="7.4" />
    </svg>
  );
}

/** Knocked out of a flood block, like every other labelled thing on the page.
 *
 *  Two things not to change:
 *
 *  Do not reach for `inline-flex` to lay the mark out. `.rq-plate-tab` sets
 *  `display: inline-block` unlayered, so the utility loses to it silently. The
 *  mark is an inline child instead, which needs no display change at all.
 *
 *  Do not add `rq-on-flood`. That class inverts the focus ring to paper, and it
 *  is for controls sitting *on* a flood surface. This block is flood but its
 *  surroundings are paper, and the ring is drawn at a 2px offset — outside the
 *  block, on the paper — so a paper ring would be invisible in light mode. The
 *  default flood ring is the visible one here, in both schemes. */
export default function PatreonBadge() {
  return (
    <a
      href={site.patreon}
      target="_blank"
      rel="noreferrer"
      className="rq-tab rq-plate-tab px-3 py-2"
    >
      <PatreonMark />
      Support on Patreon <span aria-hidden>↗</span>
    </a>
  );
}
