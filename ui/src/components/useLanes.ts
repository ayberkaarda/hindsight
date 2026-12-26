import { useState } from "react";
import type { RequestError } from "../api/client.ts";
import type { Reader } from "../api/reader.ts";
import type { Overview } from "../bindings/Overview.ts";
import { readFact, type Fact, type Watch } from "../debugger/facts.ts";
import { frameId } from "../debugger/frames.ts";
import { answerWindow, columns, windowStart, type Window } from "../debugger/ticks.ts";
import type { Answer } from "../debugger/trail.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useAnswer, useWindowWidth } from "./hooks.ts";

/** What the lanes show, all of it from the same moment. */
export interface Shown extends Window {
  facts: (Fact | null)[];
  answered: (Answer & { write: number }) | null;
  label: string | null;
}

async function read(
  reader: Reader,
  { ticks }: Window,
  overview: Overview,
  now: number,
  watch: Watch | null,
  signal: AbortSignal,
): Promise<(Fact | null)[]> {
  const facts = new Map<number, Fact>();
  // From the current tick outwards. Later ticks are quick to reach from there.
  const order = ticks.filter((tick) => tick !== null).sort((a, b) => Math.abs(a - now) - Math.abs(b - now));
  for (const tick of order) facts.set(tick, await readFact(reader, overview, tick, watch, signal));
  return ticks.map((tick) => (tick === null ? null : (facts.get(tick) ?? null)));
}

/** Loads what the lanes show. The old picture stays until all of the new one is there. */
export function useLanes(): { shown: Shown | null; late: boolean; error: RequestError | null } {
  const debug = useDebugger();
  const width = useWindowWidth();
  const moment = useDebuggerState((state) => state.moment);
  const position = useDebuggerState((state) => state.position);
  const trail = useDebuggerState((state) => state.trail);
  useDebuggerState((state) => state.selected);
  const [start, setStart] = useState<number | null>(null);
  const [shown, setShown] = useState<Shown | null>(null);

  const { overview } = debug.get();
  const { end } = overview;
  const settled = moment?.state.tick === position ? moment : null;
  const stop = trail.stops[trail.at];
  const found = stop?.answer ? answerWindow(stop.tick, stop.answer.asked, end, width) : null;
  const answered =
    stop?.answer && found?.ticks.includes(position) ? { ...stop.answer, write: stop.tick, window: found } : null;

  const size = Math.min(columns(width), end + 1);
  const first = settled && !answered ? windowStart(position, start, size, end) : start;
  if (first !== start) setStart(first);

  const label = debug.chosen()?.label ?? null;
  let watch: Watch | null = null;
  if (answered?.place) watch = { kind: "place", place: answered.place };
  else if (answered?.frame) watch = { kind: "row", label: answered.label, frame: answered.frame };
  else if (settled && label !== null) {
    const frame = frameId(settled.state, settled.frame);
    watch = frame && { kind: "row", label, frame };
  }
  const window: Window | null =
    answered?.window ??
    (first === null ? null : { ticks: Array.from({ length: size }, (_, index) => first + index), cut: null });
  const key = settled && window ? JSON.stringify([window, watch, answered?.write]) : null;
  const answer = useAnswer(key, async (reader, signal) =>
    window ? { ...window, answered, label, facts: await read(reader, window, overview, position, watch, signal) } : null,
  );
  const next = answer?.key === key ? answer.value : null;
  if (next && next !== shown) setShown(next);
  // After an error the lanes still show an earlier window.
  return { shown, late: next === null, error: answer?.key === key ? answer.error : null };
}
