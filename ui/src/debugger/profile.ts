import type { ProfileView } from "../bindings/ProfileView.ts";
import type { SegmentView } from "../bindings/SegmentView.ts";
import type { Query } from "./debugger.ts";

/** Steps from the top down to each value, as an SVG path that is one wide for each part. */
export function stairs(values: readonly number[], most: number, height: number): string {
  const steps = values.map((value) => `V${((value / Math.max(1, most)) * height).toFixed(1)}h1`);
  return `M0 0${steps.join("")}V0Z`;
}

/** A short mark in each part with at least one event. */
export const marks = (events: readonly number[]): string =>
  events.map((count, part) => (count > 0 ? `M${String(part + 0.5)} 7v5` : "")).join("");

/** The deepest place, and the part at which the way down to it begins. */
export function deepest({ deepest: depths, start, end }: ProfileView): { depth: number; tick: number; from: number } {
  const depth = depths.reduce((most, value) => Math.max(most, value), 0);
  const part = Math.max(0, depths.indexOf(depth));
  let from = part;
  while (from > 0 && (depths[from - 1] ?? 0) > depth * 0.6) from -= 1;
  const size = Math.max(1, depths.length);
  return { depth, tick: Math.round(start + ((part + 0.5) / size) * (end - start)), from: from / size };
}

/** The ticks that a question has looked at so far. */
export function searched(
  { from, action, progress: { done, total } }: Query,
  segments: readonly SegmentView[],
): { from: number; to: number } | null {
  if (total === 0 || done === 0) return null;
  const back = action.kind === "ask" ? action.direction === "back" : action.step.endsWith("Back");
  if (back) return { from: Math.min(from, segments[Math.max(0, total - done)]?.start ?? from), to: from };
  const last = segments[Math.min(segments.length, segments.length - total + done) - 1];
  return { from, to: Math.max(from, last?.end ?? from) };
}

/** How the state at the beginning of a segment is built from snapshots. */
export function restoring(segments: readonly SegmentView[], segment: number): { full: number | null; changes: number } {
  for (let index = segment - 1; index >= 0; index -= 1) {
    if (segments[index]?.complete) return { full: index, changes: segment - 1 - index };
  }
  return { full: null, changes: segment };
}
