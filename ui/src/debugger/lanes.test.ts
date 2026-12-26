import { describe, expect, it } from "vitest";
import type { Fact } from "./facts.ts";
import { distances, fit, join, lanesOf } from "./lanes.ts";
import type { Row } from "./values.ts";

const row = (head: string, outside = false): Row => ({
  label: "n",
  head,
  target: null,
  text: null,
  outside,
  ty: null,
  form: "signed",
  missing: null,
  doubt: null,
  hidden: false,
  subject: null,
  place: null,
  depth: 0,
  fold: "none",
});

const fact = (tick: number, line: number, more: Partial<Fact> = {}): Fact => ({
  tick,
  bytes: null,
  called: more.row !== undefined,
  row: null,
  place: null,
  state: {
    tick,
    depth: 1,
    access: null,
    frames: [{ function: "find", inlined: false, file: 0, line, column: 0, offset: 0xa77, instruction: "" }],
  },
  ...more,
});

const text = (cells: { text: string; mark: string; from: number; to: number }[]) =>
  cells.map(({ text, mark, from, to }) => `${text}/${mark} ${String(from)}-${String(to)}`);

describe("cells", () => {
  it("join equal values, but not over a gap", () => {
    const a = { text: "1", mark: "known" } as const;
    expect(text(join([a, a, null, a]))).toEqual(["1/known 0-2", "1/known 3-4"]);
  });

  it("shorten what does not fit", () => {
    expect(fit("0x00089310", 90)).toBe("0x00089310");
    expect(fit("0x00089310", 60)).toBe("…9310");
    expect(fit("20 92 0e 00", 50)).toBe("20 …");
    expect(fit("831209164", 30)).toBe("");
  });
});

describe("lanes", () => {
  it("show a variable only during the same call", () => {
    const facts = [
      fact(1, 9, { row: row("5") }),
      fact(2, 8),
      fact(3, 9, { row: row("7") }),
      fact(4, 9, { row: row("0x63746f62", true) }),
    ];
    const lanes = lanesOf({ facts, symbols: true, trap: 4, label: "n", answered: null }, 4);
    expect(lanes.map(({ kind }) => kind)).toEqual(["line", "value", "memory", "bytes"]);
    expect(text(lanes[0]?.cells ?? [])).toEqual(["9/known 0-1", "8/known 1-2", "9/known 2-3", "9/bad 3-4"]);
    expect(text(lanes[1]?.cells ?? [])).toEqual(["/none 0-2", "7/known 2-3", "0x63746f62/bad 3-4"]);
  });

  it("mark a value that can be an old one", () => {
    const facts = [
      fact(1, 9, { row: { ...row("5"), doubt: "unset" } }),
      fact(2, 9, { row: { ...row("5"), doubt: "reused" } }),
      fact(3, 9, { row: row("5") }),
      fact(4, 9, { row: { ...row("5"), doubt: "constant" } }),
    ];
    const lanes = lanesOf({ facts, symbols: true, trap: null, label: "n", answered: null }, 3);
    expect(text(lanes[1]?.cells ?? [])).toEqual(["5/doubt 0-2", "5/known 2-4"]);
  });

  it("show the bytes of an answer one by one", () => {
    const before = [0x18, 0x93, 0x08, 0x00];
    const after = [0x00, 0x93, 0x08, 0x00];
    const facts = [fact(1, 47, { place: before }), fact(2, 48, { place: before }), fact(3, 49, { place: after })];
    const answered = { write: 2, label: "n->next", format: "pointer", place: { start: 0x89310, length: 4 } } as const;
    const lanes = lanesOf({ facts, symbols: true, trap: null, label: null, answered }, 2);
    expect(lanes.map(({ kind }) => kind)).toEqual(["line", "value", "byte", "byte", "byte", "byte", "memory"]);
    expect(text(lanes[1]?.cells ?? [])).toEqual(["0x00089318/known 0-2", "0x00089300/past 2-3"]);
    expect(text(lanes[2]?.cells ?? [])).toEqual(["18/known 0-2", "00/past 2-3"]);
    expect(text(lanes[3]?.cells ?? [])).toEqual(["93/known 0-3"]);
  });

  it("use offsets without debug information", () => {
    const lanes = lanesOf({ facts: [fact(1, 9)], symbols: false, trap: null, label: null, answered: null }, 1);
    expect(lanes[0]).toMatchObject({ kind: "bytecode", cells: [{ text: "0x0a77" }] });
  });
});

it("counts ticks from the write and from the question", () => {
  const answered = { write: 10, asked: 90 };
  expect(distances([9, 10, 11, null, 89, 90, 91], 3, 10, answered)).toEqual([-1, "now", 1, null, -1, "asked", 1]);
  expect(distances([4, 5], null, 5, null)).toEqual([-1, "now"]);
});
