import { z } from "zod";
import type { ApiError } from "../bindings/ApiError.ts";
import type { ErrorCode } from "../bindings/ErrorCode.ts";
import type { InternalsView } from "../bindings/InternalsView.ts";
import type { JumpView } from "../bindings/JumpView.ts";
import type { MemoryView } from "../bindings/MemoryView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { ProfileView } from "../bindings/ProfileView.ts";
import type { Progress } from "../bindings/Progress.ts";
import type { SourceView } from "../bindings/SourceView.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { Subject } from "../bindings/Subject.ts";
import type { ValueView } from "../bindings/ValueView.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { isMessageKey } from "../i18n/index.ts";

const text = z.string();
const count = z.number().int().nonnegative();
const flag = z.boolean();

export const errorShape = z.object({
  // The text belongs to the key. The code only selects a page, so any other one is fine.
  code: z.custom<ErrorCode>((code) => typeof code === "string"),
  messageKey: text.refine(isMessageKey),
  details: z.record(text, text),
}) satisfies z.ZodType<ApiError>;

const outcome = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("returned") }),
  z.object({ kind: z.literal("exited"), code: count }),
  z.object({
    kind: z.literal("trapped"),
    trap: z.enum([
      "unreachable",
      "memoryOutOfBounds",
      "tableOutOfBounds",
      "undefinedElement",
      "uninitializedElement",
      "indirectCallTypeMismatch",
      "divisionByZero",
      "integerOverflow",
      "invalidConversion",
      "stackExhausted",
    ]),
  }),
  z.object({ kind: z.literal("stopped") }),
]);

export const overviewShape = z.object({
  path: text.nullable(),
  name: text,
  arguments: z.array(text),
  environment: z.array(text),
  directories: z.array(text),
  outcome: outcome.nullable(),
  end: count,
  segments: z.array(z.object({ start: count, end: count, events: count, pages: count, complete: flag })),
  events: count,
  memory: count,
  fileSize: count,
  format: count,
  damage: z.object({ offset: count, reason: text }).nullable(),
  symbols: flag,
  files: z.array(z.object({ path: text, available: flag })),
}) satisfies z.ZodType<Overview>;

export const sourceShape = z.object({
  path: text,
  text,
  code: z.array(count),
}) satisfies z.ZodType<SourceView>;

export const stateShape = z.object({
  tick: count,
  frames: z.array(
    z.object({
      function: text,
      inlined: flag,
      file: count.nullable(),
      line: count.nullable(),
      column: count,
      offset: count,
      instruction: text,
    }),
  ),
  depth: count,
  access: z.object({ start: count, length: count, write: flag }).nullable(),
}) satisfies z.ZodType<StateView>;

const subject = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("variable"), frame: count, path: text }),
  z.object({ kind: z.literal("memory"), start: count, length: count }),
  z.object({ kind: z.literal("local"), frame: count, index: count }),
  z.object({ kind: z.literal("global"), index: count }),
]) satisfies z.ZodType<Subject>;

const value: z.ZodType<ValueView> = z.lazy(() =>
  z.object({
    text,
    form: z.enum(["signed", "unsigned", "float", "bool", "char", "letter", "signedLetter", "pointer", "other"]),
    missing: z
      .enum(["optimisedOut", "notDeclared", "notStored", "operandStack", "outsideMemory", "unsupported"])
      .nullable(),
    parts: z.array(z.object({ name: text, subject: subject.nullable(), value })),
  }),
);

export const variablesShape = z.array(
  z.object({
    name: text,
    ty: text,
    parameter: flag,
    hidden: flag,
    value,
    doubt: z.enum(["reused", "constant", "unset"]).nullable(),
    subject: subject.nullable(),
    place: z.object({ start: count, length: count }).nullable(),
  }),
) satisfies z.ZodType<VariableView[]>;

export const memoryShape = z.object({ size: count, start: count, bytes: text }) satisfies z.ZodType<MemoryView>;

export const internalsShape = z.object({
  function: text,
  current: count,
  code: z.array(
    z.object({
      position: count,
      offset: count,
      text,
      file: count.nullable(),
      line: count.nullable(),
      machine: z.array(text),
    }),
  ),
  length: count,
  slots: z.array(z.object({ kind: z.enum(["parameter", "local", "operand"]), text })),
  compiled: flag,
}) satisfies z.ZodType<InternalsView>;

export const profileShape = z.object({
  start: count,
  end: count,
  deepest: z.array(count),
  average: z.array(z.number()),
  events: z.array(count),
  opened: z.array(z.object({ tick: count, path: text })),
}) satisfies z.ZodType<ProfileView>;

export const jumpShape = z.object({
  tick: count.nullable(),
  reached: z.enum(["found", "start", "end", "nothing"]),
  place: z.object({ start: count, length: count }).nullable(),
  replayed: z.array(count),
  skipped: count,
}) satisfies z.ZodType<JumpView>;

export const progressShape = z.object({ done: count, total: count, waiting: flag }) satisfies z.ZodType<Progress>;
