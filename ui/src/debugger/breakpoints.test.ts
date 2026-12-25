import { afterEach, expect, it } from "vitest";
import { loadBreakpoints, storeBreakpoints, toggle } from "./breakpoints.ts";

afterEach(() => {
  localStorage.clear();
});

it("remembers breakpoints for each recording", () => {
  const points = toggle(toggle([], "a.c", 3), "b.c", 3);
  storeBreakpoints("one", points);
  expect(loadBreakpoints("one", ["a.c", "b.c"])).toEqual(points);
  expect(loadBreakpoints("one", ["b.c"])).toEqual([{ file: "b.c", line: 3 }]);
  expect(loadBreakpoints("two", ["a.c"])).toEqual([]);
  expect(toggle(points, "a.c", 3)).toEqual([{ file: "b.c", line: 3 }]);
});

it("ignores an entry that it did not write", () => {
  for (const text of ["{", '[{"file":1}]']) {
    localStorage.setItem("hindsight.breakpoints.one", text);
    expect(loadBreakpoints("one", ["a.c"])).toEqual([]);
  }
});
