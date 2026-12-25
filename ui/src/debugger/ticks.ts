import type { SegmentView } from "../bindings/SegmentView.ts";

/** Steps of the slider that covers the timeline: more than it has pixels, but each at least one tick. */
export const sliderSteps = (end: number): number => Math.min(2000, end);

export const sliderToTick = (step: number, end: number): number =>
  step >= sliderSteps(end) ? end : Math.round((step / sliderSteps(end)) * end);

export const tickToSlider = (tick: number, end: number): number =>
  end === 0 ? 0 : Math.round((tick / end) * sliderSteps(end));

/** The segment that holds a tick. The last tick belongs to the last segment. */
export function segmentAt(segments: readonly SegmentView[], tick: number): number {
  let [low, high] = [0, segments.length - 1];
  while (low < high) {
    const middle = (low + high) >> 1;
    const segment = segments[middle];
    if (segment && tick < segment.end) high = middle;
    else low = middle + 1;
  }
  return Math.max(0, low);
}

/** Round ticks for the axis, at most five after 0. */
export function axis(end: number): number[] {
  if (end < 1) return [0];
  const raw = end / 5;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = Math.max(1, ([1, 2, 5].find((factor) => factor * power >= raw) ?? 10) * power);
  return Array.from({ length: Math.floor(end / step) + 1 }, (_, index) => index * step);
}

/** How many ticks fit next to each other. */
export const columns = (width: number): number => (width < 560 ? 4 : width < 960 ? 6 : 14);

/**
 * The first tick of the window around a tick. The window stays where it is as
 * long as the tick is inside, so a step moves the mark and not the picture.
 */
export function windowStart(tick: number, before: number | null, size: number, end: number): number {
  if (before !== null && tick >= before && tick < before + size) return Math.max(0, Math.min(before, end - size + 1));
  return Math.max(0, Math.min(end - size + 1, tick - Math.round(size * 0.64)));
}

const range = (from: number, to: number): number[] => Array.from({ length: to - from + 1 }, (_, index) => from + index);

/** Ticks next to each other. The three places from `cut` on stand for all that are left out. */
export interface Window {
  ticks: (number | null)[];
  cut: number | null;
}

/** The ticks around a write and those around the question about it. */
export function answerWindow(write: number, asked: number, end: number, width: number): Window | null {
  const narrow = width < 960;
  const small = width < 1180;
  const gap = asked - write;
  const inside = (ticks: (number | null)[], cut: number | null = null): Window | null =>
    ticks.some((tick) => tick !== null && (tick < 0 || tick > end)) ? null : { ticks, cut };
  if (narrow) return inside(range(write - 3, write + 2));
  if (gap <= 20) return inside(range(Math.max(0, write - (22 - gap)), asked));
  const last = Math.min(end, asked + (!small && end - asked < 8 ? end - asked : 3));
  const left = range(Math.max(0, write - (small ? 4 : 7)), write + 2);
  return inside([...left, null, null, null, ...range(last - (small ? 6 : 10), last)], left.length);
}
