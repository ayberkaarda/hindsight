import { describe, expect, it } from "vitest";
import type { StateView } from "../bindings/StateView.ts";
import { extend, flags, noTrail, stopAt, stopHere } from "./trail.ts";

const at = (tick: number): StateView => ({ tick, depth: 0, access: null, frames: [] });
const first = extend(noTrail, at(100), true, stopAt(at(90), "answer"));

describe("the trail", () => {
  it("begins where the question was asked", () => {
    expect(first.stops.map(({ tick, why }) => [tick, why])).toEqual([
      [100, "crash"],
      [90, "answer"],
    ]);
    expect(first.at).toBe(1);
    expect(extend(noTrail, at(5), false, stopAt(at(1), "answer")).stops[0]?.why).toBe("asked");
  });

  it("notes a step in between", () => {
    const next = extend(first, at(80), false, stopAt(at(10), "answer"));
    expect(next.stops.map(({ why }) => why)).toEqual(["crash", "answer", "moved", "answer"]);
  });

  it("forgets the other way after going back", () => {
    const next = extend({ ...first, at: 0 }, at(100), true, stopAt(at(70), "answer"));
    expect(next.stops.map(({ tick }) => tick)).toEqual([100, 70]);
  });

  it("has one mark for stops next to each other", () => {
    const trail = { stops: [98, 97, 10].map((tick) => stopAt(at(tick), "answer")), at: 0 };
    expect(flags(trail, (tick) => tick, 2)).toEqual([
      { position: 10, stops: [2] },
      { position: 98, stops: [0, 1] },
    ]);
  });
});

it("knows whether the user is still at a stop", () => {
  expect(stopHere(first, 90)).toBe(1);
  expect(stopHere(first, 91)).toBe(-1);
  expect(stopHere(noTrail, 0)).toBe(-1);
});
