import { afterEach, expect, it, vi } from "vitest";
import { RequestError } from "../api/client.ts";
import { loadBreakpoints, storeBreakpoints, toggle, withoutRefused } from "./breakpoints.ts";

const recording = (name: string, end: number, ...files: string[]) => ({
  name,
  end,
  files: files.map((path) => ({ path, available: true })),
});
const one = recording("main.wasm", 100, "a.c", "b.c");

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

it("remembers breakpoints for each recording", () => {
  const points = toggle(toggle([], "a.c", 3), "b.c", 3);
  storeBreakpoints(one, points);
  expect(loadBreakpoints(one)).toEqual(points);
  expect(toggle(points, "a.c", 3)).toEqual([{ file: "b.c", line: 3 }]);
});

it("tells programs with the same name apart", () => {
  const point = { file: "a.c", line: 3 };
  storeBreakpoints(one, [point]);
  for (const other of [recording("main.wasm", 200, "a.c", "b.c"), recording("main.wasm", 100, "a.c")]) {
    expect(loadBreakpoints(other)).toEqual([]);
    storeBreakpoints(other, []);
  }
  expect(loadBreakpoints(one)).toEqual([point]);
});

it("ignores an entry that it did not write", () => {
  storeBreakpoints(one, []);
  const key = localStorage.key(0) ?? "";
  for (const text of ["{", '[{"file":1}]', '[{"file":"gone.c","line":3}]']) {
    localStorage.setItem(key, text);
    expect(loadBreakpoints(one)).toEqual([]);
  }
});

it("works without room in the storage", () => {
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new Error("full");
  });
  expect(() => {
    storeBreakpoints(one, []);
  }).not.toThrow();
});

it("finds the breakpoint that the server refused", () => {
  const points = [3, 4].map((line) => ({ file: "a.c", line }));
  const refused = new RequestError("no_code", "error.noCode", { file: "a.c", line: "4" });
  expect(withoutRefused(points, refused)).toEqual([{ file: "a.c", line: 3 }]);
  expect(withoutRefused([{ file: "b.c", line: 4 }], refused)).toBeNull();
  expect(withoutRefused(points, new RequestError("internal", "error.internal"))).toBeNull();
});
