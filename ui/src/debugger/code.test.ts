import { describe, expect, it } from "vitest";
import type { Reader } from "../api/reader.ts";
import type { DoubtView } from "../bindings/DoubtView.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { distanceOf, machineParts, readDistances, valuesInLine } from "./code.ts";
import { rowsOf } from "./values.ts";

const at = (tick: number, offset: number): StateView => ({
  tick,
  depth: 1,
  access: null,
  frames: [{ function: "f", inlined: false, file: 0, line: 1, column: 0, offset, instruction: "op" }],
});

it("tells how far away an instruction is", async () => {
  // A loop: the instruction at 10 runs at the ticks 0, 2 and 4.
  const reader = { state: (tick: number) => Promise.resolve(at(tick, tick % 2 === 0 ? 10 : 20)) } as unknown as Reader;
  const found = await readDistances(reader, at(2, 10), 0, 4, new AbortController().signal);
  const code = { position: 0, text: "op", file: null, line: null, machine: [] };
  expect(distanceOf(found, { ...code, offset: 10 })).toBe(0);
  expect(distanceOf(found, { ...code, offset: 20 })).toBe(-1);
  expect(distanceOf(found, { ...code, offset: 30 })).toBeNull();
});

it("separates the position of a machine instruction", () => {
  expect(machineParts("  2db  je short 0x0000000000000337")).toEqual({ at: "2db", instruction: "je short 0x337" });
  expect(machineParts("    0  sub rbp, 5")).toEqual({ at: "000", instruction: "sub rbp, 5" });
});

describe("values in a line", () => {
  const variable = (name: string, text: string, doubt: DoubtView | null = null): VariableView => ({
    name,
    parameter: false,
    hidden: false,
    ty: "int",
    doubt,
    subject: null,
    place: null,
    value: { text, form: "signed", missing: null, parts: [] },
  });
  it("are those of its variables", () => {
    const rows = rowsOf([variable("n", "5"), variable("len", "7")]);
    expect(valuesInLine("while (n != next)", rows).map(({ label }) => label)).toEqual(["n"]);
  });

  it("are only the certain ones", () => {
    const rows = rowsOf([variable("a", "1", "reused"), variable("b", "2", "unset"), variable("c", "3", "constant")]);
    expect(valuesInLine("a + b + c", rows).map(({ label }) => label)).toEqual(["c"]);
  });
});
