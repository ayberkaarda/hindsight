import { expect, it } from "vitest";
import type { StateView } from "../bindings/StateView.ts";
import { findFrame, frameId, numberedFunction, omittedFrames } from "./frames.ts";

const state = (depth: number, ...names: string[]): StateView => ({
  tick: 0,
  depth,
  access: null,
  frames: names.map((name) => ({
    function: name.replace("~", ""),
    inlined: name.startsWith("~"),
    file: null,
    line: null,
    column: 0,
    offset: 0,
    instruction: "",
  })),
});

it("finds a call again when it calls something else", () => {
  const before = state(3, "~inner", "find", "count", "main");
  const inner = frameId(before, 0);
  const count = frameId(before, 2);
  expect(inner).toEqual({ level: 3, inner: 1, function: "inner" });
  expect(count).toEqual({ level: 2, inner: 0, function: "count" });
  const after = state(4, "same", "~inner", "find", "count", "main");
  expect(inner && findFrame(after, inner)).toBe(1);
  expect(count && findFrame(after, count)).toBe(3);
  expect(inner && findFrame(state(2, "count", "main"), inner)).toBe(-1);
});

it("counts the calls that were left out", () => {
  expect(omittedFrames(state(1000, "~a", "b", "b"))).toBe(998);
});

it("knows functions without a name", () => {
  expect(numberedFunction({ function: "function 21" })).toBe("21");
  expect(numberedFunction({ function: "function" })).toBeNull();
});
