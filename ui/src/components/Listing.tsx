import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef, type ReactNode } from "react";

/** A long list of instructions, of which only the visible ones are in the page. */
export function Listing({
  title,
  count,
  current,
  row,
}: {
  title: string;
  count: number;
  /** The line to keep in sight */
  current: number;
  row: (index: number) => ReactNode;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useVirtualizer({
    count,
    getScrollElement: () => scroller.current,
    estimateSize: () => 19,
    overscan: 10,
  });
  useEffect(() => {
    const { current: element } = scroller;
    if (!element || current < 0) return;
    const top = current * 19;
    if (top >= element.scrollTop && top + 57 <= element.scrollTop + element.clientHeight) return;
    element.scrollTop = top - element.clientHeight * 0.4;
  }, [current]);
  return (
    <section className="flex min-h-0 min-w-0 flex-1 flex-col pt-2.5">
      <h2 className="flex-none truncate px-5 pb-1.5">{title}</h2>
      <div ref={scroller} className="scroll min-h-0 flex-1 font-mono" tabIndex={0} role="region" aria-label={title}>
        <ol className="relative w-max min-w-full" style={{ height: list.getTotalSize() }}>
          {list.getVirtualItems().map(({ index, start }) => (
            <li key={index} className="absolute inset-x-0 top-0" style={{ transform: `translateY(${String(start)}px)` }}>
              {row(index)}
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
