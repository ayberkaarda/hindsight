import { useMemo, useRef } from "react";
import { distances, fit, lanesOf, type Cell, type Lane } from "../debugger/lanes.ts";
import { hex } from "../format.ts";
import { useText, type Text } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useLag, useWidth } from "./hooks.ts";
import { failure, functionName } from "./names.ts";
import { timelineShare } from "./Timeline.tsx";
import { useLanes, type Shown } from "./useLanes.ts";

const heights: Record<Lane["kind"], string> = {
  line: "h-[30px]",
  bytecode: "h-[30px]",
  value: "h-[34px]",
  byte: "h-[26px]",
  memory: "h-[30px]",
  bytes: "h-[30px]",
};

const marks: Record<Cell["mark"], string> = {
  known: "",
  bad: "cell-bad",
  past: "cell-past",
  write: "cell-write",
  doubt: "cell-doubt",
  none: "cell-none",
};

function LaneRow({ lane, shown, now, plot }: { lane: Lane; shown: Shown; now: number; plot: number }) {
  const text = useText();
  const { t } = text;
  const { name, note, inline } = laneNames(text, lane, shown, now);
  const count = shown.ticks.length;
  return (
    <div className={`timed border-b border-rule ${heights[lane.kind]}`}>
      <div className={`label ${inline ? "flex-row! items-center justify-start! gap-[7px]" : ""}`}>
        <b className="font-mono text-[13px] leading-[15px] text-ink">{name}</b>
        <span className="narrow:hidden">{note}</span>
      </div>
      <ul className="plot font-mono" aria-label={`${name} ${note}`}>
        {lane.cells.map((cell) => {
          // The bytes of a failed access do not exist.
          const known = lane.kind === "bytes" && cell.mark === "bad" ? t("timeline.trap") : cell.text;
          const value = cell.mark === "doubt" ? t("lanes.doubt", { value: known }) : known;
          const width = ((cell.to - cell.from) / count) * plot;
          const at = shown.ticks[cell.from];
          return (
            <li
              key={cell.from}
              className={`cell ${marks[cell.mark]}`}
              style={{
                left: `${String((cell.from / count) * 100)}%`,
                width: `${String(((cell.to - cell.from) / count) * 100)}%`,
              }}
              title={value}
            >
              {cell.mark !== "none" && (
                <>
                  <span aria-hidden="true">{fit(cell.mark === "doubt" ? `${known} ?` : known, width)}</span>
                  <span className="sr-only">
                    {t("timeline.tick", { tick: at ?? 0 })}: {value}
                  </span>
                </>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function laneNames(text: Text, { kind, name }: Lane, shown: Shown, now: number): { name: string; note: string; inline?: boolean } {
  const { t } = text;
  const { answered } = shown;
  const place = answered?.place;
  switch (kind) {
    case "line":
    case "bytecode": {
      const frame = shown.facts.find((fact) => fact?.tick === now)?.state.frames[0];
      return { name: t(`lanes.${kind}`), note: frame ? functionName(text, frame) : "" };
    }
    case "value": {
      if (name === null) return { name: t("lanes.value"), note: t("lanes.valueNone") };
      const label = name.length > 13 ? `${name.slice(0, 12)}…` : name;
      if (!place) return { name: label, note: t("lanes.valueNote") };
      return { name: label, note: t(place.whole ? "lanes.valueAt" : "lanes.written", { address: hex(place.start) }) };
    }
    case "byte": {
      const index = Number.parseInt(name?.slice(1) ?? "0", 16) - ((place?.start ?? 0) % 4096);
      const note = index === 0 ? t("lanes.first") : index + 1 === place?.length ? t("lanes.last") : "";
      return { name: name ?? "", note, inline: true };
    }
    default:
      return { name: t(`lanes.${kind}`), note: t(`lanes.${kind}Note`) };
  }
}

function Ruler({ shown, now }: { shown: Shown; now: number }) {
  const { t, number } = useText();
  const debug = useDebugger();
  const trail = useDebuggerState((state) => state.trail);
  const { ticks, cut, answered } = shown;
  const texts = distances(ticks, cut, now, answered && { write: answered.write, asked: answered.asked });
  return (
    <div className="timed">
      <div className="label h-[21px]">
        <span className="narrow:hidden">{t(answered ? "lanes.fromWrite" : "lanes.fromNow")}</span>
        <span className="hidden narrow:inline">{t("lanes.short")}</span>
      </div>
      <div
        className="plot grid h-[21px] border-l border-rule font-mono text-[12px] leading-5"
        style={{ gridTemplateColumns: `repeat(${String(ticks.length)}, minmax(0, 1fr))` }}
      >
        {ticks.map((tick, index) => {
          const stop = answered && tick !== null ? trail.stops.findIndex((found) => found.tick === tick) : -1;
          const distance = texts[index] ?? null;
          return (
            <span
              key={index}
              className={`flex items-center justify-center whitespace-nowrap ${tick === now ? "font-bold" : ""}`}
            >
              {stop >= 0 ? (
                <button
                  type="button"
                  className={`h-5 w-[22px] pb-[3px] leading-4 font-bold text-dark [clip-path:polygon(0_0,100%_0,100%_70%,50%_100%,0_70%)] ${trail.stops[stop]?.tick === now ? "bg-now" : "bg-bone"}`}
                  aria-label={t("timeline.jump", { number: stop + 1 })}
                  title={t("timeline.jump", { number: stop + 1 })}
                  onClick={() => {
                    debug.goTo(stop);
                  }}
                >
                  {stop + 1}
                </button>
              ) : typeof distance === "number" ? (
                `${distance < 0 ? "−" : "+"}${number(Math.abs(distance))}`
              ) : (
                distance && t(`lanes.${distance}`)
              )}
            </span>
          );
        })}
      </div>
    </div>
  );
}

/** The wedge that leads from the place on the timeline to the lanes. */
function Lens({ now, end, share }: { now: number; end: number; share: number }) {
  const at = end === 0 ? 0 : (now / end) * 1000 * share;
  return (
    <div className="timed" aria-hidden="true">
      <div className="label" />
      <svg className="block h-[9px] min-w-0 flex-1" viewBox="0 0 1000 10" preserveAspectRatio="none">
        <path className="fill-rule" d={`M${String(Math.max(0, at - 2))} 0L0 10H1000L${String(Math.min(1000, at + 2))} 0Z`} />
      </svg>
    </div>
  );
}

/** The ticks around the current one: which line runs, what a value is, what the memory does. */
export function Lanes({ stale }: { stale: boolean }) {
  const text = useText();
  const { t, number } = text;
  const debug = useDebugger();
  const { overview } = debug.get();
  const moment = useDebuggerState((state) => state.moment);
  const position = useDebuggerState((state) => state.position);
  const { shown, late, error } = useLanes();
  const behind = useLag(late, 150);
  const body = useRef<HTMLDivElement>(null);
  const width = useWidth(body);

  const now = shown?.ticks.includes(position) ? position : (moment?.state.tick ?? 0);
  const crash = debug.crash();
  const lanes = useMemo(
    () => (shown ? lanesOf({ ...shown, symbols: overview.symbols, trap: crash }, now) : null),
    [shown, overview, crash, now],
  );
  const count = shown?.ticks.length ?? 1;
  const column = 100 / count;
  const index = shown?.ticks.indexOf(now) ?? -1;
  return (
    <section aria-label={t("lanes.label")} className={`relative flex-none ${stale || behind ? "stale" : ""}`}>
      <Lens now={position} end={overview.end} share={timelineShare(overview)} />
      {shown ? <Ruler shown={shown} now={now} /> : <div className="h-[21px]" />}
      {error && (
        <p role="status" className="note-stale z-9 max-w-[560px]">
          {failure(text, error)}
        </p>
      )}
      <div className="relative min-h-[125px] border-t border-rule">
        <div className="timed absolute inset-0">
          <div className="label" />
          <div ref={body} className="plot border-l border-rule">
            {index >= 0 && (
              <span
                aria-hidden="true"
                className={`absolute inset-y-0 ${now === crash ? "bg-bad-ground" : "bg-now-ground"}`}
                style={{ left: `${String(index * column)}%`, width: `${String(column)}%` }}
              />
            )}
          </div>
        </div>
        <div className="relative">
          {shown && lanes?.map((lane, at) => <LaneRow key={at} lane={lane} shown={shown} now={now} plot={width} />)}
        </div>
        {shown && (
          <div className="timed pointer-events-none absolute inset-0">
            <div className="label" />
            <div className="plot">
              {shown.cut !== null && shown.answered && (
                <div
                  className="hatched absolute inset-y-0 flex items-center justify-center border-x border-bone"
                  style={{ left: `${String(shown.cut * column)}%`, width: `${String(3 * column)}%` }}
                >
                  <p className="bg-ground px-2 py-1.5 text-center text-[13px] leading-[18px]">
                    <b className="block font-mono">{number(shown.answered.asked - shown.answered.write)}</b>
                    {t(shown.answered.place ? "lanes.gap" : "lanes.gapValue")}
                  </p>
                </div>
              )}
              <input
                type="range"
                className="scrub pointer-events-auto inset-y-0 h-full"
                min={0}
                max={count - 1}
                step={1}
                value={Math.max(0, index)}
                aria-label={t("lanes.position")}
                aria-valuetext={t("timeline.tick", { tick: number(now) })}
                style={{
                  left: `calc(${String(column / 2)}% - 8px)`,
                  width: `calc(${String(100 - column)}% + 16px)`,
                }}
                onChange={(event) => {
                  const tick = shown.ticks[Number(event.target.value)];
                  if (typeof tick === "number") debug.move(tick);
                }}
              />
              <span className="scrub-focus pointer-events-none absolute inset-0" aria-hidden="true" />
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
