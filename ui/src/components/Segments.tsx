import { memo } from "react";
import type { Overview } from "../bindings/Overview.ts";
import { restoring } from "../debugger/profile.ts";
import { segmentAt } from "../debugger/ticks.ts";
import { plural, useText } from "../i18n/index.ts";
import { useDebuggerState } from "./context.ts";
import { timelineShare } from "./Timeline.tsx";

const height = 56;

/** One bar for each segment: how many pages of the memory it changed. */
const Bars = memo(function Bars({ overview, current }: { overview: Overview; current: number }) {
  const { t } = useText();
  const { segments, end } = overview;
  const most = segments.reduce((sum, { pages }) => Math.max(sum, pages), 1);
  return (
    <ul className="relative border-b-2 border-bone" style={{ height: height + 4 }}>
      {segments.map(({ start, end: stop, pages, complete }, index) => {
        const here = index === current;
        return (
          <li
            key={start}
            className="absolute inset-y-0"
            style={{ left: `${String((start / end) * 100)}%`, width: `calc(${String(((stop - start) / end) * 100)}% - 2px)` }}
          >
            {here && <span className="absolute inset-0 border-t-3 border-now bg-now-ground" />}
            <span
              className={`absolute inset-x-0 bottom-0 ${complete ? "bg-bone" : "bg-shade"}`}
              style={{ height: Math.max(1, (pages / most) * height) }}
            />
            <span className="sr-only">{t("segments.bar", { segment: index, pages })}</span>
          </li>
        );
      })}
    </ul>
  );
});

export function Segments() {
  const { t, number } = useText();
  const overview = useDebuggerState((state) => state.overview);
  const position = useDebuggerState((state) => state.position);
  const answer = useDebuggerState(({ trail: { stops, at } }) => stops[at]?.answer ?? null);
  const { segments, end } = overview;
  const current = segmentAt(segments, position);
  const segment = segments[current];
  if (!segment) return null;
  const { full, changes } = restoring(segments, current);
  const restore =
    full === null
      ? t(changes === 0 ? "segments.fromStartOnly" : plural(changes, "segments.fromStartOne", "segments.fromStart"), { count: changes })
      : t(changes === 0 ? "segments.fromFullOnly" : plural(changes, "segments.fromFullOne", "segments.fromFull"), {
          segment: full,
          count: changes,
        });
  const texts = segments.flatMap(({ start, complete }, index) => {
    const here = index === current;
    const text = here ? "segments.here" : answer?.replayed.includes(index) ? "segments.replayed" : complete ? "segments.full" : null;
    return text ? [{ index, start, here, text: t(text, { segment: index }) }] : [];
  });
  // Each name needs this part of the width. The current segment comes first.
  const names: typeof texts = [];
  for (const name of texts.toSorted((a, b) => Number(b.here) - Number(a.here))) {
    if (names.every((other) => Math.abs(other.start - name.start) > end * 0.1)) names.push(name);
  }
  const facts = [
    [t("segments.start", { segment: current }), number(segment.start)],
    [t("segments.inside"), t("segments.insideValue", { ticks: position - segment.start })],
    [t("segments.pages"), t("segments.pagesValue", { pages: segment.pages, total: Math.ceil(overview.memory / 4096) })],
    [t("segments.restore"), restore],
  ] as const;
  return (
    <section aria-label={t("segments.title")} className="flex-none">
      <div className="timed pt-1.5">
        <div className="label justify-start! whitespace-normal!">
          <b className="text-ink">{t("segments.title")}</b>
          <span>{t("segments.note")}</span>
        </div>
        <div className="plot">
          <div style={{ width: `${String(timelineShare(overview) * 100)}%` }}>
            <Bars overview={overview} current={current} />
            <div className="relative h-[19px] font-mono text-[12px] leading-[19px] whitespace-nowrap text-quiet" aria-hidden="true">
              {names.map(({ index, start, here, text }) => {
                const left = (start / end) * 100;
                return (
                  <span
                    key={index}
                    className={`absolute ${here ? "font-bold text-ink" : "narrow:hidden"}`}
                    style={left > 88 ? { right: 0 } : { left: `${String(left)}%` }}
                  >
                    {text}
                  </span>
                );
              })}
            </div>
          </div>
        </div>
      </div>
      <dl className="flex flex-wrap gap-x-7 gap-y-1 px-(--side) py-[7px] text-small leading-[18px]">
        {facts.map(([name, value]) => (
          <div key={name} className="flex flex-wrap gap-x-2">
            <dt className="text-quiet">{name}</dt>
            <dd className="font-mono">{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
