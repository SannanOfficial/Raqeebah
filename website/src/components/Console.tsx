"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { digest, short, tiny } from "@/lib/chain";
import { EVENTS, type SeedEvent } from "@/lib/events";

/**
 * One table. Three things you can do to it.
 *
 *   live    lines arrive; `source` shows which of the three ways in delivered
 *           each one, so the collection points need no second diagram
 *   search  filters these same rows
 *   alter   breaks this same chain — redact wipes the message and it holds
 *
 * Three rules keep it honest:
 *
 *   1. A row's hash is computed once, when it arrives, from the head at that
 *      moment — and is never recomputed. That is what append-only means, and
 *      it is why the display window can slide without rewriting history.
 *   2. The chain is a property of the record, not of your query. Searching
 *      filters what is shown and touches nothing else.
 *   3. Tampering recomputes forward from the altered row only. Rows above it
 *      still verify, because nothing about them changed.
 */

/** Seeded instantly on mount, so the register is usable straight away. */
const INITIAL_ROWS = 8;
/** The register fills to this and then stops. Nothing is ever dropped — a line
    you watched arrive stays findable for as long as the page is open. */
const TOTAL_ROWS = EVENTS.length;
const TICK_MS = 120;
/** How close to the bottom still counts as "following", for stick-to-bottom. */
const NEAR_BOTTOM_PX = 48;
/** Roughly one row, so the check ignores the row that just arrived. */
const ROW_HEIGHT_PX = 44;
/** A subtle edit, the kind somebody would actually make. */
const ALTERED_SUFFIX = " [edited]";

type Row = {
  seq: number;
  source: SeedEvent["lane"];
  message: string;
  status: SeedEvent["status"];
  salt: string;
  /** The hash as first written. */
  recorded: string;
  /** The hash as it stands now — differs from `recorded` only after tampering. */
  chain: string;
};

/** Deterministic salt — no Math.random, which would desync server and client. */
function saltFor(seq: number) {
  let h = 0x811c9dc5;
  const input = `raqeebah:${seq}`;
  for (let i = 0; i < input.length; i++) {
    h = Math.imul(h ^ input.charCodeAt(i), 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, "0").slice(0, 4);
}

/** One row per seeded event, in order. The register runs from genesis, so
    sequence numbers start at 0001 and every row is distinct. */
function seedAt(index: number) {
  const event = EVENTS[index];
  const seq = index + 1;
  return { seq, source: event.lane, message: event.message, status: event.status, salt: saltFor(seq) };
}

/** chain_hash = H(previous_chain_hash ‖ H(salt ‖ message)) */
async function link(previous: string, salt: string, message: string) {
  return digest(`${previous}:${await digest(`${salt}:${message}`)}`);
}

export default function Console() {
  const [rows, setRows] = useState<Row[]>([]);
  /** Bumped by replay, to rebuild the register from genesis. */
  const [generation, setGeneration] = useState(0);
  const [live, setLive] = useState(true);
  const [query, setQuery] = useState("");
  const [tamper, setTamper] = useState<{ seq: number; mode: "altered" | "redacted" } | null>(null);
  /** Which entry the buttons act on. A seq, not an index — indices shift as
      rows tail off. Null means "choose one for me". */
  const [selected, setSelected] = useState<number | null>(null);
  const [onScreen, setOnScreen] = useState(true);
  const [reduced, setReduced] = useState(false);

  const rootRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const streamingRef = useRef(false);
  const nextRef = useRef(0);
  const rowsRef = useRef<Row[]>([]);

  // Mirrors `rows` for the 1800ms interval, which must not re-subscribe every
  // time a line arrives.
  useEffect(() => {
    rowsRef.current = rows;
  }, [rows]);

  useEffect(() => {
    const q = window.matchMedia("(prefers-reduced-motion: reduce)");
    const apply = () => setReduced(q.matches);
    apply();
    q.addEventListener("change", apply);
    return () => q.removeEventListener("change", apply);
  }, []);

  // Nothing to animate for someone who isn't looking at it.
  useEffect(() => {
    const node = rootRef.current;
    if (!node) return;
    const observer = new IntersectionObserver(([e]) => setOnScreen(e.isIntersecting), {
      rootMargin: "80px",
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    let alive = true;
    // With motion off there is nothing to watch, so the register arrives whole.
    const count = reduced ? TOTAL_ROWS : INITIAL_ROWS;
    (async () => {
      const seeded: Row[] = [];
      let head = "";
      for (let i = 0; i < count; i++) {
        const base = seedAt(i);
        head = await link(head, base.salt, base.message);
        seeded.push({ ...base, recorded: head, chain: head });
      }
      if (!alive) return;
      nextRef.current = count;
      setRows(seeded);
    })();
    return () => {
      alive = false;
    };
  }, [reduced, generation]);

  useEffect(() => {
    const box = scrollRef.current;
    if (!box || !streamingRef.current) return;
    const distance = box.scrollHeight - box.scrollTop - box.clientHeight;
    if (distance - ROW_HEIGHT_PX <= NEAR_BOTTOM_PX) box.scrollTop = box.scrollHeight;
  }, [rows]);

  const complete = rows.length >= TOTAL_ROWS;
  // Tampering stops the fill: chasing a moving list while trying to look at one
  // row is no use, and pausing to look is honest.
  const streaming =
    live && onScreen && !reduced && !tamper && rows.length > 0 && !complete;

  useEffect(() => {
    streamingRef.current = streaming;
  }, [streaming]);

  useEffect(() => {
    if (!streaming) return;
    let alive = true;
    const id = setInterval(async () => {
      const current = rowsRef.current;
      if (current.length >= TOTAL_ROWS) return;
      const head = current[current.length - 1]?.chain ?? "";
      const base = seedAt(nextRef.current++);
      const hash = await link(head, base.salt, base.message);
      if (!alive) return;
      // No slice. The register keeps everything, which is exactly what lets
      // search find a line long after it arrived.
      setRows((prev) => [...prev, { ...base, recorded: hash, chain: hash }]);
    }, TICK_MS);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [streaming]);

  const verifies = useCallback((row: Row) => row.chain === row.recorded, []);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return rows;
    return rows.filter((r) => r.message.toLowerCase().includes(q));
  }, [rows, query]);

  // A pick only counts while its row is on screen. Once it tails off, or a new
  // search excludes it, this reads as "choose one for me" again — derived, so
  // there is no stale state to clear and nothing to keep in sync.
  const picked = useMemo(
    () => (selected !== null && shown.some((r) => r.seq === selected) ? selected : null),
    [selected, shown],
  );

  /** The entry the buttons will act on: the reader's pick, else the middle of
      whatever is currently visible — which is what scopes it to the search. */
  const target = useMemo(() => {
    if (shown.length === 0) return null;
    return shown.find((r) => r.seq === picked) ?? shown[Math.floor(shown.length / 2)];
  }, [shown, picked]);

  const applyTamper = useCallback(async (mode: "altered" | "redacted") => {
    if (!target) return;
    const at = rows.findIndex((r) => r.seq === target.seq);
    if (at === -1) return;
    const next = [...rows];
    // Everything above the tampered row is untouched, so the chain resumes
    // from its hash rather than from genesis.
    let head = at > 0 ? next[at - 1].chain : "";
    for (let i = at; i < next.length; i++) {
      // Redaction wipes the message but keeps content_hash — exactly what
      // tombstone_event() does — so this recomputes to the same value and the
      // chain holds. Altering does not.
      const message =
        i === at && mode === "altered" ? next[i].message + ALTERED_SUFFIX : next[i].message;
      head = await link(head, next[i].salt, message);
      next[i] = { ...next[i], chain: head };
    }
    setRows(next);
    setTamper({ seq: next[at].seq, mode });
    // Reflect an automatic pick back into the radio, so it is obvious which
    // row was hit — and so the other verb can be tried on the same row.
    setSelected(next[at].seq);
    // And make sure it is actually on screen. An automatic target can sit well
    // outside the viewport, which would leave "chain broken" with no visible
    // cause — the very thing the visible-target rule exists to prevent.
    const seq = next[at].seq;
    requestAnimationFrame(() => {
      scrollRef.current
        ?.querySelector(`[data-seq="${seq}"]`)
        ?.scrollIntoView({ block: "center", behavior: reduced ? "auto" : "smooth" });
    });
  }, [rows, target, reduced]);

  const reset = useCallback(() => {
    setRows((prev) => prev.map((r) => ({ ...r, chain: r.recorded })));
    setTamper(null);
  }, []);

  /** Once the register is full the control refills it, so a returning reader
      can still watch it arrive. */
  const replay = useCallback(() => {
    setTamper(null);
    setSelected(null);
    setRows([]);
    setLive(true);
    setGeneration((n) => n + 1);
  }, []);

  /** Picking a row pauses the feed, so the row you aimed at stays put. */
  const pick = useCallback((seq: number) => {
    setSelected(seq);
    setLive(false);
  }, []);


  const brokenRows = rows.filter((r) => !verifies(r));
  const first = brokenRows[0];
  const hidden = brokenRows.filter((r) => !shown.includes(r)).length;
  const status = first
    ? [
        `chain broken at ${String(first.seq).padStart(4, "0")}`,
        brokenRows.length === 1
          ? "that entry no longer verifies"
          : `that entry and the ${brokenRows.length - 1} after it no longer verify`,
        // A search can hide part of the damage; saying so keeps it honest.
        hidden > 0 ? `${hidden} hidden by the search` : null,
      ]
        .filter(Boolean)
        .join(" · ")
    : tamper?.mode === "redacted"
      ? `content removed · chain intact · ${rows.length} entries verified`
      : `chain verified · ${rows.length} entries`;

  return (
    <div ref={rootRef}>
      {/* --- controls -------------------------------------------------- */}
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
        <button
          type="button"
          aria-pressed={streaming}
          onClick={complete ? replay : () => setLive((v) => !v)}
          disabled={reduced || (!!tamper && !complete)}
          className="rq-btn flex items-center gap-2"
        >
          <span
            aria-hidden
            className="inline-block h-2.5 w-2.5"
            style={{
              backgroundColor: streaming ? "currentColor" : "transparent",
              border: "2px solid currentColor",
            }}
          />
          {reduced ? "static" : complete ? "replay" : streaming ? "live" : "paused"}
        </button>

        <div className="flex min-w-[12rem] flex-1 items-center gap-3">
          <label htmlFor="rq-search" className="rq-tab shrink-0" style={{ color: "var(--rq-muted)" }}>
            search
          </label>
          <input
            id="rq-search"
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="declined"
            autoComplete="off"
            spellCheck={false}
            className="rq-input"
          />
        </div>

        <p className="rq-mono shrink-0" aria-live="polite">
          {shown.length} of {rows.length} shown
        </p>
      </div>

      {/* --- the register ---------------------------------------------- */}
      {/* A fixed viewport onto a register that keeps growing to 36 rows. The
          header sticks; rows scroll under it. */}
      <div
        ref={scrollRef}
        className="mt-5 max-h-[22rem] overflow-auto border-y-[3px] border-ink"
      >
        {/* `border-separate`, not `border-collapse`: in the collapsed model a
            sticky header leaves its borders behind. That is also why the row
            hairlines sit on the cells — `<tr>` borders are not painted in the
            separate model. */}
        <table className="w-full min-w-[19rem] border-separate border-spacing-0 text-left sm:min-w-[32rem]">
          <caption className="sr-only">
            Live log entries with the source that delivered each one and its chain hash
          </caption>
          <thead>
            <tr className="rq-mono sticky top-0 z-10 bg-paper [&>th]:border-b [&>th]:border-rule [&>th]:bg-paper">
              <th scope="col" className="w-[4.25rem] py-2 font-normal sm:w-24" style={{ color: "var(--rq-muted)" }}>seq</th>
              <th scope="col" className="hidden w-20 py-2 font-normal sm:table-cell" style={{ color: "var(--rq-muted)" }}>source</th>
              <th scope="col" className="py-2 pr-4 font-normal sm:pr-8" style={{ color: "var(--rq-muted)" }}>entry</th>
              <th scope="col" className="w-20 py-2 pl-3 font-normal sm:w-28" style={{ color: "var(--rq-muted)" }}>chain</th>
            </tr>
          </thead>
          <tbody>
            {shown.map((row) => {
              const linked = verifies(row);
              const isRedacted = tamper?.seq === row.seq && tamper.mode === "redacted";
              const isAltered = tamper?.seq === row.seq && tamper.mode === "altered";
              return (
                <tr
                  key={row.seq}
                  data-seq={row.seq}
                  className="rq-mono [&>td]:border-b [&>td]:border-rule last:[&>td]:border-b-0"
                >
                  <td className="py-2.5">
                    {/* A native radio group: one tab stop for the whole table,
                        with arrow keys moving between rows. The label makes the
                        sequence number itself the target. */}
                    <label className="flex cursor-pointer items-center gap-2">
                      <input
                        type="radio"
                        name="rq-target"
                        className="rq-pick"
                        checked={picked === row.seq}
                        onChange={() => pick(row.seq)}
                        aria-label={`Target entry ${String(row.seq).padStart(4, "0")}`}
                      />
                      <span style={{ color: "var(--rq-muted)" }}>
                        {String(row.seq).padStart(4, "0")}
                      </span>
                    </label>
                  </td>
                  <td className="hidden py-2.5 sm:table-cell" style={{ color: "var(--rq-muted)" }}>{row.source}</td>
                  <td
                    className="max-w-[8.5rem] truncate py-2.5 pr-4 sm:max-w-none sm:pr-8"
                    style={{ color: linked ? "var(--rq-ink)" : "var(--rq-muted)" }}
                  >
                    {isRedacted ? (
                      <>
                        <span
                          aria-hidden
                          className="mr-2 inline-block h-[0.7em] w-[7ch] max-w-[40%] align-baseline"
                          style={{ backgroundColor: "var(--rq-muted)" }}
                        />
                        <span style={{ color: "var(--rq-muted)" }}>redacted</span>
                      </>
                    ) : (
                      <>
                        {row.message}
                        {isAltered && ALTERED_SUFFIX}
                        {row.status === "failure" && (
                          <span style={{ color: "var(--rq-muted)" }}> · failure</span>
                        )}
                      </>
                    )}
                  </td>
                  <td className="relative py-2.5 pl-3">
                    {/* The chain: an unbroken flood rule while every link
                        verifies, simply absent where one does not. */}
                    <span
                      aria-hidden
                      className="absolute inset-y-0 left-0 w-[3px]"
                      style={{ backgroundColor: linked ? "var(--rq-flood)" : "transparent" }}
                    />
                    <span
                      style={{
                        color: linked ? "var(--rq-ink)" : "var(--rq-muted)",
                        textDecoration: linked ? "none" : "line-through",
                      }}
                    >
                      <span className="sm:hidden">{tiny(row.chain)}</span>
                      <span className="hidden sm:inline">{short(row.chain)}</span>
                    </span>
                  </td>
                </tr>
              );
            })}
            {rows.length > 0 && shown.length === 0 && (
              <tr>
                <td colSpan={4} className="rq-note py-6">
                  No entry here matches “{query.trim()}”. Clear the box to see them all.
                </td>
              </tr>
            )}
            {rows.length === 0 && (
              <tr>
                <td colSpan={4} className="rq-note py-6">
                  Opening the register…
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      <p className="rq-mono mt-3" aria-live="polite" data-chain-status="">
        {rows.length === 0 ? "computing chain…" : status}
      </p>

      <div className="mt-6 flex flex-wrap gap-2">
        <button
          type="button"
          aria-pressed={tamper?.mode === "altered"}
          onClick={() => applyTamper("altered")}
          disabled={!target}
          className="rq-btn"
        >
          alter an entry
        </button>
        <button
          type="button"
          aria-pressed={tamper?.mode === "redacted"}
          onClick={() => applyTamper("redacted")}
          disabled={!target}
          className="rq-btn"
        >
          redact one
        </button>
        <button type="button" onClick={reset} disabled={!tamper} className="rq-btn">
          reset
        </button>
      </div>

      <p className="rq-note mt-5 max-w-[64ch]">
        {tamper
          ? "The stream is paused so you can look. Reset to start it again."
          : `Pick a row to choose the target${
              picked === null ? ", or leave it and one gets chosen for you" : ""
            }.${
              complete ? "" : " Picking pauses the feed so it stays put."
            } Every line stays in the register, so search always finds what you saw.`}
      </p>
    </div>
  );
}
