import { describe, expect, it } from "vitest";
import { answerWindow, axis, segmentAt, sliderSteps, sliderToTick, tickToSlider, windowStart } from "./ticks.ts";

const end = 831_209_171;

describe("the slider", () => {
  it("reaches both ends exactly", () => {
    expect(sliderToTick(0, end)).toBe(0);
    expect(sliderToTick(sliderSteps(end), end)).toBe(end);
    expect(tickToSlider(end, end)).toBe(sliderSteps(end));
    expect(tickToSlider(0, 0)).toBe(0);
  });

  it("comes back to the same step", () => {
    for (const step of [1, 777, 1999]) expect(tickToSlider(sliderToTick(step, end), end)).toBe(step);
  });

  it.each([1, 7, 1692, 2000, 2001, 5000])("moves by at least one tick in a recording of %i ticks", (short) => {
    for (let tick = 0; tick < short; tick += 1) {
      expect(sliderToTick(tickToSlider(tick, short) + 1, short)).toBeGreaterThan(tick);
      expect(sliderToTick(tickToSlider(tick + 1, short) - 1, short)).toBeLessThan(tick + 1);
    }
  });
});

describe("segments", () => {
  const segments = [0, 50, 100].map((start) => ({ start, end: start + 50, events: 0, pages: 0, complete: false }));
  it.each([
    [0, 0],
    [49, 0],
    [50, 1],
    [149, 2],
    [150, 2],
  ])("tick %i is in segment %i", (tick, segment) => {
    expect(segmentAt(segments, tick)).toBe(segment);
  });
});

describe("the axis", () => {
  it("has a few round ticks", () => {
    expect(axis(end)).toEqual([0, 200_000_000, 400_000_000, 600_000_000, 800_000_000]);
    expect(axis(4_812_067_331)).toHaveLength(5);
    expect(axis(3)).toEqual([0, 1, 2, 3]);
    expect(axis(0)).toEqual([0]);
  });
});

describe("the window of ticks", () => {
  it("stays while the tick is inside", () => {
    expect(windowStart(105, 100, 14, end)).toBe(100);
    expect(windowStart(114, 100, 14, end)).toBe(105);
  });

  it("never leaves the recording", () => {
    expect(windowStart(end, null, 14, end)).toBe(end - 13);
    expect(windowStart(0, null, 14, end)).toBe(0);
    expect(windowStart(2, null, 14, 5)).toBe(0);
  });

  it("shows the write and the question without a gap if they are close", () => {
    const found = answerWindow(1000, 1007, end, 1440);
    expect(found?.cut).toBeNull();
    expect(found?.ticks).toHaveLength(23);
    expect(found?.ticks.at(-1)).toBe(1007);
  });

  it("cuts out what is between them", () => {
    const found = answerWindow(1000, 5000, end, 1440);
    expect(found?.ticks.slice(8, 14)).toEqual([1001, 1002, null, null, null, 4993]);
    expect(found?.cut).toBe(10);
    expect(answerWindow(1000, 5000, end, 400)?.ticks).toEqual([997, 998, 999, 1000, 1001, 1002]);
  });

  it("is not possible if the narrow one would leave the recording", () => {
    expect(answerWindow(1, 5000, end, 400)).toBeNull();
  });
});
