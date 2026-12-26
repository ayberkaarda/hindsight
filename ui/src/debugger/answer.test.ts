import { describe, expect, it, vi } from "vitest";
import type { StateView } from "../bindings/StateView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { answerPlace, readChange } from "./answer.ts";
import { overview, readerWith, state, variable } from "./fixtures.ts";
import type { Answer } from "./trail.ts";

const { signal } = new AbortController();
const write = state(40, { access: { start: 18, length: 1, write: true } }, "f");
const answer: Answer = {
  label: "n",
  asked: 100,
  frame: null,
  place: { start: 16, length: 4, whole: true },
  format: "unsigned",
  written: write.access,
  replayed: [],
  skipped: 0,
  milliseconds: 1,
};
const text = (parts: { text: string }[] | undefined) => parts?.map(({ text }) => text).join("");

describe("the place of an answer", () => {
  it("is that of the value, or what was written of a large one", () => {
    expect(answerPlace({ start: 16, length: 4 }, write)).toEqual({ start: 16, length: 4, whole: true });
    expect(answerPlace({ start: 16, length: 80 }, write)).toEqual({ start: 18, length: 1, whole: false });
    expect(answerPlace(null, write)).toEqual({ start: 18, length: 1, whole: false });
  });

  it("does not exist without a write to the memory", () => {
    expect(answerPlace(null, state(40, {}, "f"))).toBeNull();
    expect(answerPlace(null, state(40, { access: { start: 0, length: 4, write: false } }, "f"))).toBeNull();
  });
});

describe("the change", () => {
  it("has the bytes before and after the write in this order", async () => {
    const memory = vi.fn((tick: number, start: number, length: number) =>
      Promise.resolve({ size: 65536, start, bytes: (tick === 40 ? "01" : "02").padEnd(length * 2, "0") }),
    );
    const reader = readerWith({ memory, state: (tick: number) => Promise.resolve(state(tick, {}, "f")) });
    const change = await readChange(reader, overview, write, answer, signal);
    expect(text(change?.before)).toBe("1");
    expect(text(change?.after)).toBe("2");
    // The four bytes before the first written one, those with it, and the next four
    expect(change?.strip).toMatchObject({ start: 12 });
    expect(change?.strip?.bytes).toHaveLength(12);
  });

  it("is that of a variable outside of the memory, without an uncertain value before it", async () => {
    const at = (doubt: VariableView["doubt"], value: string) => [variable("n", value, { doubt })];
    const reader = readerWith({
      state: (tick: number): Promise<StateView> => Promise.resolve(state(tick, {}, "f")),
      variables: (tick: number) => Promise.resolve(tick === 40 ? at("unset", "7") : at("unset", "8")),
    });
    const frame = { level: 1, inner: 0, function: "f" };
    const change = await readChange(reader, overview, write, { ...answer, place: null, written: null, frame }, signal);
    expect(text(change?.before)).toBe("");
    expect(text(change?.after)).toBe("8");
    expect(change?.strip).toBeNull();
  });
});
