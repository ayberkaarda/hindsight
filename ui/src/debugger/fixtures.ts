import type { Reader } from "../api/reader.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { VariableView } from "../bindings/VariableView.ts";

/** A small recording for the tests. */
export const overview: Overview = {
  path: "test.hsr",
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
  files: [{ path: "a.c", available: true }],
};

export const variable = (name: string, text: string, more: Partial<VariableView> = {}): VariableView => ({
  name,
  parameter: false,
  hidden: false,
  ty: "int",
  doubt: null,
  subject: { kind: "variable", frame: 0, path: name },
  place: { start: 16, length: 4 },
  value: { text, form: "signed", missing: null, parts: [] },
  ...more,
});

const frame = { inlined: false, file: 0, line: 1, column: 0, offset: 0, instruction: "" };

/** A tick at which `functions` run, the innermost one first. */
export const state = (tick: number, more: Partial<StateView> = {}, ...functions: string[]): StateView => ({
  tick,
  depth: functions.length,
  access: null,
  frames: functions.map((name) => ({ ...frame, function: name })),
  ...more,
});

/** Answers only the questions that a test names. */
export const readerWith = (answers: Partial<Record<keyof Reader, unknown>>): Reader => answers as unknown as Reader;
