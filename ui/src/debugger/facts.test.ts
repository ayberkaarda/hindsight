import { describe, expect, it, vi } from "vitest";
import { RequestError } from "../api/client.ts";
import { readBytes, readFact, readRow } from "./facts.ts";
import { overview, readerWith, state, variable } from "./fixtures.ts";

const { signal } = new AbortController();
const frame = { level: 1, inner: 0, function: "main" };

describe("bytes", () => {
  it("are nothing outside of the memory", async () => {
    const memory = vi.fn().mockRejectedValue(new RequestError("outside_memory", "error.outsideMemory"));
    expect(await readBytes(readerWith({ memory }), overview, 5, { start: 65534, length: 4 })).toBeNull();
    expect(memory).not.toHaveBeenCalled();
    expect(await readBytes(readerWith({ memory }), overview, 5, { start: 65532, length: 4 })).toBeNull();
  });

  it("are not nothing if the request failed", async () => {
    const memory = vi.fn().mockRejectedValue(new RequestError("unreachable", "error.unreachable"));
    await expect(readBytes(readerWith({ memory }), overview, 5, { start: 0, length: 4 })).rejects.toThrow("unreachable");
  });
});

describe("a fact", () => {
  const reader = (write: boolean) =>
    readerWith({
      state: (tick: number) => Promise.resolve(state(tick, { access: { start: 0, length: 1, write } }, "f", "main")),
      memory: (tick: number) => Promise.resolve({ size: 65536, start: 0, bytes: tick.toString(16).padStart(2, "0") }),
      variables: (_: number, index: number) => Promise.resolve([variable("n", String(index))]),
    });

  it("has the bytes after a write and those before a read", async () => {
    expect((await readFact(reader(true), overview, 5, null, signal)).bytes).toEqual([6]);
    expect((await readFact(reader(false), overview, 5, null, signal)).bytes).toEqual([5]);
    // There is nothing after the last tick.
    expect((await readFact(reader(true), overview, 100, null, signal)).bytes).toBeNull();
  });

  it("has the variable of its own call", async () => {
    const watch = { kind: "row", label: "n", frame } as const;
    expect(await readFact(reader(false), overview, 5, watch, signal)).toMatchObject({ called: true, row: { head: "1" } });
    const other = { ...watch, frame: { ...frame, function: "gone" } };
    expect(await readFact(reader(false), overview, 5, other, signal)).toMatchObject({ called: false, row: null });
    expect(await readRow(reader(false), state(5, {}, "main"), "n", frame)).toMatchObject({ head: "0" });
  });

  it("has the watched bytes at the tick itself", async () => {
    const watch = { kind: "place", place: { start: 0, length: 1 } } as const;
    expect((await readFact(reader(true), overview, 5, watch, signal)).place).toEqual([5]);
  });
});
