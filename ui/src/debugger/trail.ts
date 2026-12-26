import type { AccessView } from "../bindings/AccessView.ts";
import type { PlaceView } from "../bindings/PlaceView.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { FrameId } from "./frames.ts";
import type { Format } from "./values.ts";

/** The bytes of an answer. `whole` tells whether they are the value or only what was written of it. */
export interface AnswerPlace extends PlaceView {
  whole: boolean;
}

/** What is known about the write that a question found. */
export interface Answer {
  label: string;
  /** The tick of the question */
  asked: number;
  /** The call that the variable belongs to */
  frame: FrameId | null;
  /** The bytes to show before and after the write */
  place: AnswerPlace | null;
  format: Format;
  /** What the instruction writes */
  written: AccessView | null;
  replayed: number[];
  skipped: number;
  milliseconds: number;
}

/** A place that the user can come back to. */
export interface Stop {
  tick: number;
  line: number | null;
  offset: number;
  why: "crash" | "asked" | "moved" | "answer";
  answer: Answer | null;
}

export interface Trail {
  stops: readonly Stop[];
  at: number;
}

export const noTrail: Trail = { stops: [], at: 0 };

export function stopAt(state: StateView, why: Stop["why"], answer: Answer | null = null): Stop {
  const frame = state.frames[0];
  return { tick: state.tick, line: frame?.line ?? null, offset: frame?.offset ?? 0, why, answer };
}

/** Adds an answer. What came after the current stop is forgotten. */
export function extend(trail: Trail, from: StateView, crashed: boolean, answer: Stop): Trail {
  const stops = trail.stops.slice(0, trail.at + 1);
  if (stops.length === 0) stops.push(stopAt(from, crashed ? "crash" : "asked"));
  else if (stops.at(-1)?.tick !== from.tick) stops.push(stopAt(from, "moved"));
  stops.push(answer);
  return { stops, at: stops.length - 1 };
}

/** The stop that the user is at, or -1 after moving away by hand. */
export const stopHere = ({ stops, at }: Trail, position: number): number => (stops[at]?.tick === position ? at : -1);

/** Stops that share a mark because they are close to each other. */
interface Flag {
  /** In percent of the timeline */
  position: number;
  stops: number[];
}

/** The marks on the timeline. Each needs `room` percent of the width. */
export function flags(trail: Trail, percent: (tick: number) => number, room: number): Flag[] {
  const found: Flag[] = [];
  const sorted = trail.stops
    .map(({ tick }, index) => ({ position: percent(tick), index }))
    .sort((a, b) => a.position - b.position);
  for (const { position, index } of sorted) {
    const last = found.at(-1);
    if (last && position - last.position < room) {
      last.stops.push(index);
      last.stops.sort((a, b) => a - b);
      last.position = position;
    } else found.push({ position, stops: [index] });
  }
  return found;
}
