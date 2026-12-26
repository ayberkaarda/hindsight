import { memo, useRef } from "react";
import type { Overview } from "../bindings/Overview.ts";
import type { ProfileView } from "../bindings/ProfileView.ts";
import { deepest, marks, searched, stairs } from "../debugger/profile.ts";
import { axis, sliderSteps, sliderToTick, tickToSlider } from "../debugger/ticks.ts";
import { flags, stopHere } from "../debugger/trail.ts";
import { fileName } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useWidth } from "./hooks.ts";

const depthHeight = 78;
/** Enough for a mark with three numbers */
const flagWidth = 60;

/** How much of the width the recording takes. A damaged file ends earlier than the run did. */
export const timelineShare = (overview: Overview): number => (overview.damage ? 0.93 : 1);

const percent = (tick: number, end: number): number => (end === 0 ? 0 : (tick / end) * 100);

/** Names of files that fit next to each other. */
function visible(opened: ProfileView["opened"], end: number, width: number) {
  let free = 0;
  return opened.flatMap(({ tick, path }) => {
    const name = fileName(path);
    const left = (percent(tick, end) / 100) * width;
    const room = name.length * 7.3;
    if (left < free || left + room > width) return [];
    free = left + room + 10;
    return [{ tick, name }];
  });
}

/** Everything that does not move. It is drawn once, however often the position changes. */
const Picture = memo(function Picture({ overview, width }: { overview: Overview; width: number }) {
  const { t, language, number } = useText();
  const profile = useDebuggerState((state) => state.profile);
  const failed = useDebuggerState((state) => state.profileFailed);
  const waiting = t(failed ? "timeline.failed" : "timeline.measuring");
  const { end } = overview;
  const deep = profile && deepest(profile);
  const average = profile && profile.average.reduce((sum, value) => sum + value, 0) / profile.average.length;
  const parts = profile?.deepest.length ?? 1;
  const deepLeft = (deep?.from ?? 0) * width;
  const compact = (tick: number, style: "long" | "short") =>
    new Intl.NumberFormat(language, { notation: "compact", compactDisplay: style }).format(tick);
  return (
    <>
      <div className="relative h-[17px] font-mono text-note" aria-hidden="true">
        {visible(profile?.opened ?? [], end, width).map(({ tick, name }) => (
          <span
            key={tick}
            className="absolute whitespace-nowrap"
            style={{ left: `${String(percent(tick, end))}%` }}
          >
            {name}
          </span>
        ))}
      </div>
      <svg className="block h-3 w-full" viewBox={`0 0 ${String(parts)} 12`} preserveAspectRatio="none" aria-hidden="true">
        <path className="stroke-shade" d={marks(profile?.events ?? [])} vectorEffect="non-scaling-stroke" />
        <path
          className="stroke-ink stroke-2"
          d={(profile?.opened ?? []).map(({ tick }) => `M${((tick / end) * parts).toFixed(2)} 0v12`).join("")}
          vectorEffect="non-scaling-stroke"
        />
      </svg>
      <div className="relative border-t-2 border-bone">
        <svg
          className="block w-full"
          height={depthHeight}
          viewBox={`0 0 ${String(parts)} ${String(depthHeight)}`}
          preserveAspectRatio="none"
          role="img"
          aria-label={
            deep && average !== null
              ? t("timeline.summary", {
                  depth: deep.depth,
                  tick: deep.tick,
                  average: number(average, { maximumFractionDigits: 1 }),
                })
              : waiting
          }
        >
          {profile && deep && (
            <>
              <path className="fill-deep" d={stairs(profile.deepest, deep.depth, depthHeight)} />
              <path className="fill-shade" d={stairs(profile.average, deep.depth, depthHeight)} />
            </>
          )}
        </svg>
        <span
          className={`absolute bottom-0 text-note whitespace-nowrap text-quiet ${deep ? "narrow:hidden" : ""}`}
          aria-hidden="true"
          style={
            deepLeft > 90
              ? { right: `${String(100 - (deep?.from ?? 0) * 100)}%`, marginRight: 8 }
              : { left: `${String((deep?.from ?? 0) * 100)}%`, marginLeft: deep ? 60 : 8 }
          }
        >
          {deep ? t("timeline.deep", { depth: deep.depth }) : waiting}
        </span>
      </div>
      <div className="relative h-[18px] border-t border-rule font-mono text-[12px] leading-[17px] text-quiet" aria-hidden="true">
        {axis(end).map((tick) => (
          <span
            key={tick}
            className="absolute border-l border-edge pl-1 whitespace-nowrap"
            style={{ left: `${String(percent(tick, end))}%` }}
          >
            {tick === 0 ? (
              t("timeline.zero")
            ) : percent(tick, end) < 92 ? (
              <>
                <span className="narrow:hidden">{compact(tick, "long")}</span>
                <span className="hidden narrow:inline">{compact(tick, "short")}</span>
              </>
            ) : null}
          </span>
        ))}
      </div>
    </>
  );
});

/** The bar that shows how much a question has looked at. */
function Searched({ overview }: { overview: Overview }) {
  const query = useDebuggerState((state) => state.query);
  const range = query && searched(query, overview.segments);
  if (!range) return null;
  const [from, to] = [percent(range.from, overview.end), percent(range.to, overview.end)];
  return (
    <div
      className="pointer-events-none absolute top-[31px] h-[78px] border-x-2 border-now bg-now-ground opacity-75"
      style={{ left: `${String(from)}%`, width: `${String(to - from)}%` }}
    />
  );
}

function Cursor({ end, width }: { end: number; width: number }) {
  const { t, number } = useText();
  const debug = useDebugger();
  const position = useDebuggerState((state) => state.position);
  return (
    <>
      <div
        aria-hidden="true"
        className="pointer-events-none absolute top-[17px] bottom-0 left-0 w-0 will-change-transform"
        style={{ transform: `translateX(${String((percent(position, end) / 100) * width)}px)` }}
      >
        <span className="absolute inset-y-0 -left-px w-0.5 bg-now" />
        <span className="absolute bottom-0 -left-1.5 size-3 bg-now [clip-path:polygon(50%_0,100%_45%,100%_100%,0_100%,0_45%)]" />
      </div>
      <input
        type="range"
        className="scrub top-[17px] -left-2 h-[108px] w-[calc(100%+16px)]"
        min={0}
        max={sliderSteps(end)}
        step={1}
        value={tickToSlider(position, end)}
        aria-label={t("timeline.position")}
        aria-valuetext={t("timeline.tick", { tick: number(position) })}
        onChange={(event) => {
          debug.move(sliderToTick(Number(event.target.value), end));
        }}
      />
      <span className="scrub-focus pointer-events-none absolute inset-0 top-4" aria-hidden="true" />
    </>
  );
}

function Flags({ end, width }: { end: number; width: number }) {
  const { t } = useText();
  const debug = useDebugger();
  const trail = useDebuggerState((state) => state.trail);
  const current = useDebuggerState((state) => stopHere(state.trail, state.position));
  return flags(trail, (tick) => percent(tick, end), (flagWidth / Math.max(1, width)) * 100).map(({ position, stops }) => {
    const here = stops.includes(current);
    const target = here ? current : (stops.at(-1) ?? 0);
    return (
      <button
        key={position}
        type="button"
        className={`absolute top-[66px] h-[22px] min-w-[22px] border-2 border-ground px-1.5 font-mono text-[12px] leading-4 font-bold whitespace-nowrap text-dark ${here ? "bg-now" : "bg-bone"}`}
        style={{
          left: `${String(position)}%`,
          transform: `translateX(${position > 97 ? "-100%" : position < 3 ? "0" : "-50%"})`,
        }}
        onClick={() => {
          debug.goTo(target);
        }}
      >
        {stops.map((stop) => stop + 1).join(" ")}
        <span className="sr-only">, {t("timeline.jump", { number: target + 1 })}</span>
      </button>
    );
  });
}

/** The whole recording at a glance. `still` leaves out everything that moves. */
export function Timeline({ still = false }: { still?: boolean }) {
  const { t } = useText();
  const overview = useDebuggerState((state) => state.overview);
  const plot = useRef<HTMLDivElement>(null);
  const width = useWidth(plot);
  const { end } = overview;
  return (
    <section aria-label={t("timeline.label")} className="flex-none">
      <div className="timed">
        <div className="label justify-start! pt-px whitespace-normal!">
          <span className="leading-[17px] narrow:leading-[14px]">{t("timeline.events")}</span>
          <b className="mt-[11px] text-ink narrow:mt-1">{t("timeline.depth")}</b>
          <span className="narrow:hidden">{t("timeline.average")}</span>
          <span className="narrow:hidden">{t("timeline.deepest")}</span>
        </div>
        <div className="plot">
          <div ref={plot} className="relative" style={{ width: `${String(timelineShare(overview) * 100)}%` }}>
            <Picture overview={overview} width={width} />
            {!still && <Searched overview={overview} />}
            {still && overview.outcome?.kind === "trapped" && (
              <>
                <span className="absolute top-[17px] right-0 bottom-[17px] w-0.5 bg-bad" aria-hidden="true" />
                <span className="absolute top-[66px] right-0 bg-bad px-[7px] text-[12px] leading-5 font-bold text-dark">
                  {t("timeline.trap")}
                </span>
              </>
            )}
            {!still && <Cursor end={end} width={width} />}
            {!still && <Flags end={end} width={width} />}
          </div>
          {overview.damage && (
            <div className="hatched absolute top-[29px] right-0 bottom-[18px] left-[93%] flex items-center border-l-2 border-bad">
              <span className="bg-ground px-[5px] py-[3px] text-center text-note font-bold slim:p-0 slim:whitespace-nowrap slim:[writing-mode:vertical-rl]">{t("damage.missing")}</span>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
