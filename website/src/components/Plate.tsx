import type { ReactNode } from "react";

/**
 * A framed plate with its name knocked out of a flood tab at the top-left.
 *
 * The tab is the labelling device for the whole page. Plates are parallel
 * capabilities, not a sequence, so they are named rather than numbered.
 */
export default function Plate({
  id,
  tab,
  title,
  intro,
  className = "",
  children,
}: {
  id: string;
  tab: string;
  title: string;
  intro?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <section id={id} aria-labelledby={`${id}-title`} className={`rq-plate relative ${className}`}>
      {/* The tab sits on the plate's top rule, half in and half out. */}
      <span className="rq-tab rq-plate-tab absolute -top-[3px] left-6 -translate-y-1/2 sm:left-8">
        {tab}
      </span>

      <div className="px-5 pb-8 pt-12 sm:px-8 sm:pb-10 sm:pt-14">
        <h2 id={`${id}-title`} className="rq-plate-title max-w-[18ch]">
          {title}
        </h2>
        {intro && <div className="rq-body mt-4 max-w-[58ch]">{intro}</div>}
        <div className="mt-8">{children}</div>
      </div>
    </section>
  );
}
