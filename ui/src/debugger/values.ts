import type { DoubtView } from "../bindings/DoubtView.ts";
import type { FormView } from "../bindings/FormView.ts";
import type { MissingView } from "../bindings/MissingView.ts";
import type { PartView } from "../bindings/PartView.ts";
import type { PlaceView } from "../bindings/PlaceView.ts";
import type { Subject } from "../bindings/Subject.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import { hex, hexBytes, letters, littleEndian, readable } from "../format.ts";

/** A variable, or a part of one, as a line in a list. */
export interface Row {
  /** How a program would write it, as in `n->next` */
  label: string;
  /** The value itself. An address has eight digits. */
  head: string;
  /** What a pointer leads to */
  target: string | null;
  /** The four letters that an address outside of the memory is made of */
  text: string | null;
  outside: boolean;
  ty: string | null;
  /** How its bytes are to be read */
  form: FormView;
  missing: MissingView | null;
  doubt: DoubtView | null;
  hidden: boolean;
  subject: Subject | null;
  place: PlaceView | null;
  depth: number;
  /** Whether it has parts, and whether they follow */
  fold: "none" | "open" | "closed";
}

const openParts = 6;

function describe(text: string): Pick<Row, "head" | "target" | "text" | "outside"> {
  const [, address, target] = /^(0x[0-9a-f]+)(?: -> (.*))?$/s.exec(text) ?? [];
  if (address === undefined) return { head: text, target: null, text: null, outside: false };
  const value = Number.parseInt(address, 16);
  const outside = target?.startsWith("<outside") ?? false;
  const bytes = [0, 8, 16, 24].map((shift) => (value >>> shift) & 255);
  const words = outside && !letters(bytes).includes("·");
  return {
    head: address.length <= 10 ? hex(value) : address,
    target: outside || target === undefined || target === "()" ? null : target,
    text: words ? letters(bytes) : null,
    outside,
  };
}

/** A local of a program without debug information. */
function slot(variable: VariableView): Pick<Row, "label" | "head" | "target" | "form"> {
  const { ty, value } = variable;
  const bits = ty === "i32" ? 32 : ty === "i64" ? 64 : null;
  const digits = bits && BigInt.asUintN(bits, BigInt(value.text)).toString(16).padStart(bits / 4, "0");
  // The bytecode knows no signs, so whole numbers are written like addresses.
  const form = digits ? "pointer" : value.form;
  return { label: `s${variable.name}`, head: digits ? `0x${digits}` : value.text, target: digits ? value.text : null, form };
}

function partLabel(parent: string, pointer: boolean, part: PartView): string {
  if (part.subject?.kind === "variable") return readable(part.subject.path);
  if (part.name === "*") return `*${parent}`;
  return /^\d+$/.test(part.name) ? `${parent}[${part.name}]` : `${parent}${pointer ? "->" : "."}${readable(part.name)}`;
}

/** All lines of a list. `folds` holds what the user opened or closed, or opens `"all"`. */
export function rowsOf(variables: readonly VariableView[], folds: Readonly<Record<string, boolean>> | "all" = {}): Row[] {
  const rows: Row[] = [];
  const add = (
    row: Pick<Row, "label" | "ty" | "doubt" | "hidden" | "subject" | "place" | "depth">,
    value: VariableView["value"],
    given: Partial<Row> = {},
  ) => {
    const { parts, form, missing } = value;
    const few = row.depth === 0 && parts.length <= openParts;
    const fold = parts.length === 0 ? "none" : (folds === "all" || (folds[row.label] ?? few)) ? "open" : "closed";
    rows.push({ ...row, ...describe(readable(value.text)), form, ...given, missing, fold });
    if (fold !== "open") return;
    const pointer = form === "pointer";
    for (const part of parts) {
      const label = partLabel(row.label, pointer, part);
      const { subject } = part;
      const { hidden } = row;
      add({ label, ty: null, doubt: null, hidden, subject, place: null, depth: row.depth + 1 }, part.value);
    }
  };
  // What the function computes is more interesting than what it was given.
  const symbols = variables.every(({ subject }) => subject?.kind !== "local");
  const ordered = symbols ? variables.toSorted((a, b) => Number(a.parameter) - Number(b.parameter)) : variables;
  for (const variable of ordered) {
    const { name, ty, doubt, hidden, subject, place, value } = variable;
    add({ label: readable(name), ty: readable(ty), doubt, hidden, subject, place, depth: 0 }, value, symbols ? {} : slot(variable));
  }
  return rows;
}

/** Whether a value can be another one than the program has. Constants are certain. */
export const uncertain = ({ doubt }: Pick<Row, "doubt">): boolean => doubt === "reused" || doubt === "unset";

/** A line of the list by its label, also if it is folded away. */
export function findRow(variables: readonly VariableView[], label: string): Row | null {
  // The label of a part contains the name of the variable, wherever its stars and dots are.
  const possible = variables.filter(({ name, hidden }) => !hidden && label.includes(readable(name)));
  return rowsOf(possible, "all").find((row) => row.label === label) ?? null;
}

/** The line to begin with: the pointer that a trap used, or else the first one with a value. */
export function choose(rows: readonly Row[], label: string | null, address: number | null): Row | null {
  const usable = rows.filter((row) => !row.missing && !row.hidden);
  return (
    usable.find((row) => row.label === label) ??
    (address === null ? undefined : usable.find((row) => row.outside && row.head === hex(address))) ??
    usable[0] ??
    null
  );
}

/** How bytes are written as a value. */
export type Format = "pointer" | "signed" | "unsigned" | "bytes";

export function formatOf(form: FormView, length: number): Format {
  if (length > 8) return "bytes";
  switch (form) {
    case "pointer":
      return "pointer";
    case "signed":
    case "signedLetter":
      return "signed";
    case "unsigned":
    case "letter":
      return "unsigned";
    default:
      return "bytes";
  }
}

export function decode(bytes: readonly number[], format: Format): string {
  const value = littleEndian(bytes);
  switch (format) {
    case "pointer":
      return `0x${value.toString(16).padStart(8, "0")}`;
    case "unsigned":
      return value.toString();
    case "signed":
      return BigInt.asIntN(bytes.length * 8, value).toString();
    case "bytes":
      return hexBytes(bytes);
  }
}

/** The parts of a new value that are different from the old one. */
export function compare(before: string, after: string): { text: string; changed: boolean }[] {
  // Digits next to each other belong to one byte, or to nothing in a decimal number.
  if (before.length !== after.length || !/^0x|^[0-9a-f]{2}( |$)/.test(after)) return [{ text: after, changed: false }];
  const pieces = after.match(/^0x|[0-9a-f]{2}| /g) ?? [];
  const parts: { text: string; changed: boolean }[] = [];
  let at = 0;
  for (const text of pieces) {
    const changed = before.slice(at, at + text.length) !== text;
    const last = parts.at(-1);
    if (last?.changed === changed) last.text += text;
    else parts.push({ text, changed });
    at += text.length;
  }
  return parts;
}
