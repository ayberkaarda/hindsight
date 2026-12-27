import { describe, expect, it } from "vitest";
import type { Query } from "./debugger.ts";
import { deepest, marks, restoring, searched, stairs } from "./profile.ts";

const segments = [0, 1, 2, 3].map((index) => ({
  start: index * 100,
  end: index * 100 + 100,
  events: 0,
  pages: 0,
  complete: index === 1,
}));

it("draws depth and events", () => {
  expect(stairs([1, 2], 2, 10)).toBe("M0 0V5.0h1V10.0h1V0Z");
  expect(marks([0, 2])).toBe("M1.5 7v5");
});

it("finds the deepest place", () => {
  const profile = { start: 0, end: 80, deepest: [2, 2, 7, 9], average: [], events: [], opened: [] };
  expect(deepest(profile)).toEqual({ depth: 9, tick: 70, from: 0.5 });
});

describe("the ticks that were searched", () => {
  const query = (direction: "back" | "forward", from: number, done: number, total: number): Query => ({
    from,
    asked: null,
    progress: { done, total, waiting: false },
    action: { kind: "ask", subject: { kind: "global", index: 0 }, direction },
  });
  it("grow back from the question", () => {
    expect(searched(query("back", 350, 0, 4), segments)).toBeNull();
    expect(searched(query("back", 350, 1, 4), segments)).toEqual({ from: 300, to: 350 });
    expect(searched(query("back", 350, 4, 4), segments)).toEqual({ from: 0, to: 350 });
  });
  it("grow forward from the question", () => {
    expect(searched(query("forward", 150, 1, 3), segments)).toEqual({ from: 150, to: 200 });
    expect(searched(query("forward", 150, 3, 3), segments)).toEqual({ from: 150, to: 400 });
  });
});

it("knows what a state is built from", () => {
  expect(restoring(segments, 3)).toEqual({ full: 1, changes: 1 });
  expect(restoring(segments, 2)).toEqual({ full: 1, changes: 0 });
  expect(restoring(segments, 1)).toEqual({ full: null, changes: 1 });
});
