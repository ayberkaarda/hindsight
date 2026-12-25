import { afterEach, describe, expect, it, vi } from "vitest";
import type { Reader } from "../api/reader.ts";
import type { Action } from "../bindings/Action.ts";
import type { JumpView } from "../bindings/JumpView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { Debugger } from "./debugger.ts";

const overview: Overview = {
  name: "test.wasm",
  arguments: [],
  environment: [],
  directories: [],
  outcome: { kind: "trapped", trap: "unreachable" },
  end: 100,
  segments: [{ start: 0, end: 100, events: 0, pages: 0, complete: true }],
  events: 0,
  memory: 65536,
  fileSize: 1,
  format: 1,
  damage: null,
  symbols: true,
  files: [],
};

const variable: VariableView = {
  name: "n",
  parameter: false,
  hidden: false,
  ty: "int",
  doubt: null,
  subject: { kind: "variable", frame: 0, path: "n" },
  place: { start: 16, length: 4 },
  value: { text: "5", missing: null, parts: [] },
};

const frame = { function: "f", inlined: false, file: null, line: 1, column: 0, offset: 0, instruction: "" };
const state = (tick: number): StateView => ({ tick, depth: 1, access: null, frames: [frame] });

/** A debugger whose questions are answered by the test. */
function setUp() {
  const asked: { action: Action; signal: AbortSignal; answer: (view: JumpView) => void }[] = [];
  const reader = {
    state: (tick: number) => Promise.resolve(state(tick)),
    variables: () => Promise.resolve([variable]),
    profile: () => new Promise(() => undefined),
    progress: () => Promise.resolve({ done: 2, total: 5 }),
    jump: (_id: string, _tick: number, action: Action, signal: AbortSignal) =>
      new Promise<JumpView>((answer, fail) => {
        asked.push({ action, signal, answer });
        signal.addEventListener("abort", () => {
          fail(new Error("aborted"));
        });
      }),
  } as unknown as Reader;
  const debug = new Debugger(reader, overview);
  debug.start();
  return { debug, asked };
}

const found = (tick: number): JumpView => ({ tick, reached: "found", place: null, replayed: [0], skipped: 0 });

afterEach(() => {
  vi.useRealTimers();
});

describe("the debugger", () => {
  it("goes to the answer of a question and back", async () => {
    const { debug, asked } = setUp();
    await vi.waitFor(() => {
      expect(debug.settled()).not.toBeNull();
    });
    debug.askChosen();
    asked[0]?.answer(found(40));
    await vi.waitFor(() => {
      expect(debug.settled()?.state.tick).toBe(40);
    });
    expect(debug.get().trail.stops.map(({ why }) => why)).toEqual(["crash", "answer"]);
    debug.move(50);
    debug.jump(-1);
    expect(debug.get().position).toBe(40);
    debug.jump(-1);
    expect(debug.get().position).toBe(100);
  });

  it("cancels a question that takes long", async () => {
    const { debug, asked } = setUp();
    await vi.waitFor(() => {
      expect(debug.settled()).not.toBeNull();
    });
    debug.askChosen();
    await vi.waitFor(() => {
      expect(debug.get().query?.progress).toEqual({ done: 2, total: 5 });
    });
    debug.escape();
    expect(asked[0]?.signal.aborted).toBe(true);
    expect(debug.get().query).toBeNull();
    expect(debug.get().note).toMatchObject({ key: "note.cancelled", values: { done: 2, total: 5 } });
    expect(debug.get().position).toBe(100);
  });

  it("does not queue steps, but moving ends a step", async () => {
    const { debug, asked } = setUp();
    void debug.step("lineBack");
    void debug.step("lineBack");
    expect(asked).toHaveLength(1);
    debug.move(3);
    expect(asked[0]?.signal.aborted).toBe(true);
    void debug.step("lineBack");
    asked[1]?.answer(found(2));
    await vi.waitFor(() => {
      expect(debug.get().position).toBe(2);
    });
  });

  it("says when a run found nothing", async () => {
    const { debug, asked } = setUp();
    void debug.step("runBack");
    asked[0]?.answer({ tick: 0, reached: "start", place: null, replayed: [0], skipped: 0 });
    await vi.waitFor(() => {
      expect(debug.get().note?.key).toBe("note.startWithoutBreakpoints");
    });
    void debug.step("out");
    asked[1]?.answer({ tick: null, reached: "nothing", place: null, replayed: [0], skipped: 0 });
    await vi.waitFor(() => {
      expect(debug.get().note?.key).toBe("note.noCall");
    });
    expect(debug.get().position).toBe(0);
  });
});
