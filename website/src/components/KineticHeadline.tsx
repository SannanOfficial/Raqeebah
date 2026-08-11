"use client";

import { useEffect, useRef } from "react";

/**
 * The one thing on the page that warps.
 *
 * Each letter's `wdth` and `wght` axes respond to how close the pointer is,
 * within a range narrow enough that the word never stops being readable. The
 * page is about watching; this is the page watching back.
 *
 * No pointer (touch, keyboard) and no motion preference both fall back to the
 * static display setting — the headline just sits there, fully legible.
 */

const RADIUS = 320;
const WDTH = { near: 145, far: 100 };
const WGHT = { near: 800, far: 700 };

export default function KineticHeadline({ text }: { text: string }) {
  const rootRef = useRef<HTMLSpanElement>(null);
  const frame = useRef(0);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    if (!window.matchMedia("(pointer: fine)").matches) return;

    const letters = Array.from(
      root.querySelectorAll<HTMLElement>("[data-kinetic-letter]"),
    );
    let pointer: { x: number; y: number } | null = null;

    const paint = () => {
      frame.current = 0;
      for (const letter of letters) {
        const box = letter.getBoundingClientRect();
        let t = 0;
        if (pointer) {
          const dx = pointer.x - (box.left + box.width / 2);
          const dy = pointer.y - (box.top + box.height / 2);
          // Ease the falloff so the effect concentrates near the cursor.
          t = Math.max(0, 1 - Math.hypot(dx, dy) / RADIUS) ** 2;
        }
        const wdth = Math.round(WDTH.far + (WDTH.near - WDTH.far) * t);
        const wght = Math.round(WGHT.far + (WGHT.near - WGHT.far) * t);
        letter.style.fontVariationSettings = `"wdth" ${wdth}, "wght" ${wght}`;
      }
    };

    const schedule = () => {
      frame.current ||= requestAnimationFrame(paint);
    };

    const onMove = (event: PointerEvent) => {
      pointer = { x: event.clientX, y: event.clientY };
      schedule();
    };
    const onLeave = () => {
      pointer = null;
      schedule();
    };

    window.addEventListener("pointermove", onMove, { passive: true });
    document.addEventListener("pointerleave", onLeave);
    schedule();

    return () => {
      window.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerleave", onLeave);
      if (frame.current) cancelAnimationFrame(frame.current);
    };
  }, []);

  return (
    <span ref={rootRef} aria-label={text}>
      {text.split("").map((char, i) => (
        <span
          key={`${char}-${i}`}
          data-kinetic-letter=""
          aria-hidden
          className="rq-kinetic-letter"
        >
          {char === " " ? " " : char}
        </span>
      ))}
    </span>
  );
}
