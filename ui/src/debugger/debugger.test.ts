import { afterEach, describe, expect, it, vi } from "vitest";
import { RequestError } from "../api/client.ts";
import type { Action } from "../bindings/Action.ts";
import type { JumpView } from "../bindings/JumpView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { ProfileView } from "../bindings/ProfileView.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { Debugger } from "./debugger.ts";
import { overview, readerWith, state, variable } from "./fixtures.ts";

const profile: ProfileView = { start: 0, end: 100, deepest: [1], average: [1], events: [0], opened: [] };
const unreachable = new RequestError("unreachable", "error.unreachable");

/** A debugger whose questions are answered by the test. */
function setUp(more: Partial<Overview> = {}) {
  const asked: {
    action: Action;
    signal: AbortSignal;
    answer: (view: JumpView) => void;
    fail: (error: unknown) => void;
  }[] = [];
  const reader = {
    state: vi.fn((tick: number): Promise<StateView> => Promise.resolve(state(tick, {}, "f", "main"))),
    variables: vi.fn((): Promise<VariableView[]> => Promise.resolve([variable("n", "5")])),
    profile: vi.fn((): Promise<ProfileView> => Promise.resolve(profile)),
    progress: vi.fn(() => Promise.resolve({ done: 2, total: 5, waiting: false })),
    jump: (_id: string, _tick: number, action: Action, signal: AbortSignal) =>
      new Promise<JumpView>((answer, fail) => {
        asked.push({ action, signal, answer, fail });
        signal.addEventListener("abort", () => {
          fail(new Error("aborted"));
        });
      }),
  };
  const debug = new Debugger(readerWith(reader), { ...overview, ...more });
  const settled = () =>
    vi.waitFor(() => {
      expect(debug.settled()).not.toBeNull();
    });
  debug.start();
  return { debug, asked, reader, settled };
}

const found = (tick: number): JumpView => ({ tick, reached: "found", place: null, replayed: [0], skipped: 0 });
const nothing: JumpView = { tick: null, reached: "nothing", place: null, replayed: [0], skipped: 0 };
/** Lets everything run that is already answered. */
const idle = () => new Promise((resolve) => setTimeout(resolve));

/** A promise that the test settles. */
function later<T>() {
  let answer: (value: T) => void = () => undefined;
  let fail: (error: unknown) => void = () => undefined;
  const promise = new Promise<T>((resolve, reject) => {
    answer = resolve;
    fail = reject;
  });
  return { promise, answer, fail };
}

afterEach(() => {
  localStorage.clear();
});

describe("a question", () => {
  it("leads to its answer and back", async () => {
    const { debug, asked, settled } = setUp();
    await settled();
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

  it("can be cancelled if it takes long", async () => {
    const { debug, asked, settled } = setUp();
    await settled();
    debug.askChosen();
    await vi.waitFor(() => {
      expect(debug.get().query?.progress).toEqual({ done: 2, total: 5, waiting: false });
    });
    debug.escape();
    expect(asked[0]?.signal.aborted).toBe(true);
    expect(debug.get().query).toBeNull();
    expect(debug.get().note).toMatchObject({ key: "note.cancelled", values: { done: 2, total: 5 } });
    expect(debug.get().position).toBe(100);
    debug.get().note?.again?.run();
    expect(asked).toHaveLength(2);
  });

  it.each([
    ["moving away", (debug: Debugger) => { debug.move(70); }, 70],
    ["Escape", (debug: Debugger) => { debug.escape(); }, 100],
  ])("is over after %s, also while the state of its answer loads", async (_, leave, position) => {
    const { debug, asked, reader, settled } = setUp();
    await settled();
    const slow = later<StateView>();
    reader.state.mockImplementation((tick) => (tick === 40 ? slow.promise : Promise.resolve(state(tick, {}, "f"))));
    debug.askChosen();
    asked[0]?.answer(found(40));
    await idle();
    leave(debug);
    slow.answer(state(40, {}, "f"));
    await idle();
    expect(debug.get().position).toBe(position);
    expect(debug.get().trail.stops).toEqual([]);
  });

  it("does not end a newer one", async () => {
    const { debug, asked, settled } = setUp();
    await settled();
    debug.askChosen();
    debug.askChosen();
    await vi.waitFor(() => {
      expect(debug.get().query?.progress.done).toBe(2);
    });
    expect(asked.map(({ signal }) => signal.aborted)).toEqual([true, false]);
    debug.escape();
    expect(asked[1]?.signal.aborted).toBe(true);
  });

  it("tells whether it waits for the questions of other tabs", async () => {
    const { debug, reader, settled } = setUp();
    reader.progress.mockResolvedValueOnce({ done: 0, total: 0, waiting: true });
    reader.progress.mockResolvedValueOnce({ done: 0, total: 0, waiting: false });
    await settled();
    const seen: (boolean | undefined)[] = [];
    debug.subscribe(() => seen.push(debug.get().query?.progress.waiting));
    debug.askChosen();
    await vi.waitFor(() => {
      expect(debug.get().query?.progress.done).toBe(2);
    });
    expect(seen.filter((waiting) => waiting !== undefined)).toEqual([false, true, false, false]);
    debug.escape();
  });

  it("waits until the panels show the position", async () => {
    const { debug, asked, settled } = setUp();
    await settled();
    debug.move(20);
    debug.askChosen();
    expect(asked).toHaveLength(0);
    await vi.waitFor(() => {
      expect(asked).toHaveLength(1);
    });
    expect(debug.get().position).toBe(20);
  });

  it("is forgotten if the user leaves before that", async () => {
    const { debug, asked, settled } = setUp();
    await settled();
    debug.move(20);
    debug.askChosen();
    debug.move(30);
    await settled();
    debug.move(40);
    debug.askChosen();
    debug.escape();
    await settled();
    await idle();
    expect(asked).toHaveLength(0);
  });

  it("says why there is no answer", async () => {
    const { debug, asked, reader, settled } = setUp();
    await settled();
    debug.askChosen();
    asked[0]?.answer(nothing);
    await vi.waitFor(() => {
      expect(debug.get().note).toMatchObject({ key: "note.neverWritten", values: { label: "n" } });
    });
    reader.variables.mockResolvedValue([variable("n", "5", { subject: null })]);
    debug.move(10);
    await settled();
    debug.askChosen();
    expect(debug.get().note).toMatchObject({ key: "note.noAnswer", values: { label: "n" } });
    reader.variables.mockResolvedValue([]);
    debug.move(11);
    await settled();
    debug.askChosen();
    expect(debug.get().note?.key).toBe("note.nothingToAsk");
  });

  it("is about the memory while its panel is open", async () => {
    const { debug, asked, settled } = setUp();
    await settled();
    debug.toggleMemory();
    debug.askChosen();
    expect(asked[0]?.action).toMatchObject({ kind: "ask", direction: "back", subject: { kind: "memory", start: 16, length: 4 } });
  });

  it("writes the bytes in the form of the value", async () => {
    const { debug, asked, reader, settled } = setUp();
    // A type can have any name, so only the server knows whether it has a sign.
    const value = { text: "7", form: "unsigned", missing: null, parts: [] } as const;
    reader.variables.mockResolvedValue([variable("n", "7", { ty: "int_like", value: { ...value, parts: [] } })]);
    await settled();
    debug.move(99);
    await settled();
    debug.askChosen();
    asked[0]?.answer({ ...found(40), place: { start: 16, length: 4 } });
    await vi.waitFor(() => {
      expect(debug.get().trail.stops.at(-1)?.answer).toMatchObject({ format: "unsigned", place: { whole: true } });
    });
  });
});

describe("a step", () => {
  it("does not wait in a queue, but moving ends it", async () => {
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

  it("says when there is nothing", async () => {
    const { debug, asked } = setUp();
    void debug.step("runBack");
    asked[0]?.answer({ ...nothing, tick: 0, reached: "start" });
    await vi.waitFor(() => {
      expect(debug.get().note?.key).toBe("note.startWithoutBreakpoints");
    });
    expect(debug.get().position).toBe(0);
    void debug.step("out");
    asked[1]?.answer(nothing);
    await vi.waitFor(() => {
      expect(debug.get().note?.key).toBe("note.noCall");
    });
    await debug.step("lineBack");
    expect(debug.get().note?.key).toBe("note.start");
    debug.move(100);
    await debug.step("line");
    expect(debug.get().note?.key).toBe("note.end");
    expect(asked).toHaveLength(2);
  });

  it("cannot leave a function after the program returned, but goes back into it", async () => {
    const { debug, asked, reader, settled } = setUp({ outcome: { kind: "returned" } });
    reader.state.mockImplementation((tick) => Promise.resolve(tick === 100 ? state(100) : state(tick, {}, "main")));
    debug.start();
    await vi.waitFor(() => {
      expect(debug.ended()).toBe(true);
    });
    await settled();
    await debug.step("outBack");
    expect(debug.get().note?.key).toBe("note.ended");
    expect(asked).toHaveLength(0);
    void debug.step("lineBack");
    asked[0]?.answer(found(99));
    await vi.waitFor(() => {
      expect(debug.get().position).toBe(99);
    });
    expect(debug.ended()).toBe(false);
  });

  it("goes over instructions without debug information", () => {
    const { debug, asked } = setUp({ symbols: false });
    void debug.step("lineBack");
    expect(asked[0]?.action).toMatchObject({ step: "instructionBack" });
    void debug.step("intoBack");
    debug.move(50);
    void debug.step("into");
    expect(debug.get().position).toBe(51);
  });
});

describe("breakpoints", () => {
  const point = (line: number) => ({ file: "a.c", line });

  it("are sent with a run, but not with a line", () => {
    const { debug, asked } = setUp();
    debug.breakpoint("a.c", 3, [3, 4]);
    void debug.step("runBack");
    debug.move(50);
    void debug.step("line");
    expect(asked.map(({ action }) => action)).toMatchObject([{ breakpoints: [point(3)] }, { breakpoints: [] }]);
  });

  it("are there again the next time", () => {
    const { debug } = setUp();
    debug.breakpoint("a.c", 3, [3, 4]);
    expect(debug.get().changed).toEqual({ line: 3, on: true });
    expect(setUp().debug.get().breakpoints).toEqual([point(3)]);
  });

  it("need code, but can always be removed", () => {
    const { debug } = setUp();
    debug.breakpoint("a.c", 7, [3, 4]);
    expect(debug.get().note).toMatchObject({ key: "note.noCode", values: { line: "7" } });
    expect(debug.get().breakpoints).toEqual([]);
    debug.breakpoint("a.c", 7, [7]);
    // The lines with code are others now.
    debug.breakpoint("a.c", 7, [3, 4]);
    expect(debug.get().breakpoints).toEqual([]);
    expect(debug.get().changed).toEqual({ line: 7, on: false });
  });

  it("without code are dropped and do not keep a run from starting", async () => {
    const { debug, asked } = setUp();
    for (const line of [3, 7]) debug.breakpoint("a.c", line, [3, 7]);
    void debug.step("runBack");
    asked[0]?.fail(new RequestError("no_code", "error.noCode", { file: "a.c", line: "7", near: "3" }));
    await vi.waitFor(() => {
      expect(asked).toHaveLength(2);
    });
    expect(asked[1]?.action).toMatchObject({ breakpoints: [point(3)] });
    asked[1]?.answer(found(20));
    await vi.waitFor(() => {
      expect(debug.get().position).toBe(20);
    });
    expect(debug.get().note).toBeNull();
    expect(setUp().debug.get().breakpoints).toEqual([point(3)]);
  });
});

describe("a failed request", () => {
  it("is told and can be repeated", async () => {
    const { debug, reader, settled } = setUp();
    await settled();
    reader.state.mockRejectedValueOnce(unreachable);
    debug.move(20);
    await vi.waitFor(() => {
      expect(debug.get().note?.key).toBe("error.unreachable");
    });
    debug.get().note?.again?.run();
    await settled();
    expect(debug.get().note).toBeNull();
    expect(debug.get().moment?.state.tick).toBe(20);
  });

  it("does not matter after the user has left", async () => {
    const { debug, reader, settled } = setUp();
    await settled();
    const slow = later<StateView>();
    reader.state.mockReturnValueOnce(slow.promise);
    debug.move(20);
    debug.move(30);
    slow.fail(unreachable);
    await settled();
    expect(debug.get().note).toBeNull();
  });

  it("asks for the call depth again", async () => {
    const { debug, reader, settled } = setUp();
    reader.profile.mockRejectedValue(unreachable);
    await settled();
    const other = setUp();
    other.reader.profile.mockRejectedValue(unreachable);
    other.debug.start();
    await vi.waitFor(() => {
      expect(other.debug.get()).toMatchObject({ profileFailed: true, note: { key: "error.unreachable" } });
    });
    other.reader.profile.mockResolvedValue({ ...profile, deepest: [9] });
    other.debug.get().note?.again?.run();
    await vi.waitFor(() => {
      expect(other.debug.get()).toMatchObject({ profileFailed: false, note: null, profile: { deepest: [9] } });
    });
    debug.start();
    await vi.waitFor(() => {
      expect(debug.get().profileFailed).toBe(true);
    });
    reader.profile.mockResolvedValue({ ...profile, deepest: [8] });
    debug.show("debug");
    await vi.waitFor(() => {
      expect(debug.get().profile?.deepest).toEqual([8]);
    });
  });
});

describe("the memory panel", () => {
  it("never leaves the memory", () => {
    const { debug } = setUp();
    debug.toggleMemory();
    debug.goToMemory(65534, 65536);
    expect(debug.get().memory).toEqual({ top: 65408, start: 65532, length: 4 });
    // The memory can be smaller at an earlier tick.
    debug.goToMemory(4095, 4096);
    expect(debug.get().memory).toMatchObject({ start: 4092 });
    debug.changeMemory({ length: 1 });
    debug.goToMemory(65535, 65536);
    expect(debug.get().memory).toMatchObject({ start: 65535, length: 1 });
    debug.changeMemory({ length: 4 });
    expect(debug.get().memory).toMatchObject({ start: 65532, length: 4 });
    debug.changeMemory({ top: -64, start: -1 });
    expect(debug.get().memory).toMatchObject({ top: 0, start: 0 });
  });
});

it("shows the variables of the chosen function", async () => {
  const { debug, reader, settled } = setUp();
  await settled();
  debug.chooseFrame(1);
  await vi.waitFor(() => {
    expect(debug.get().moment?.frame).toBe(1);
  });
  expect(reader.variables).toHaveBeenLastCalledWith(100, 1);
  debug.move(50);
  await settled();
  expect(debug.get().moment?.frame).toBe(0);
});

it("leaves what is open from the inside out", async () => {
  const { debug, asked, settled } = setUp();
  await settled();
  debug.toggleMemory();
  debug.askMemory();
  asked[0]?.answer(found(40));
  await vi.waitFor(() => {
    expect(debug.settled()?.state.tick).toBe(40);
  });
  debug.show("internals");
  debug.escape();
  expect(debug.get().view).toBe("debug");
  debug.escape();
  expect(debug.get().position).toBe(100);
  expect(debug.get().memory).not.toBeNull();
  debug.escape();
  expect(debug.get().memory).toBeNull();
});
