import type { PlaceView } from "../bindings/PlaceView.ts";
import { hex, hexByte, hexBytes } from "../format.ts";
import type { Fact } from "./facts.ts";
import { decode, uncertain, type Format } from "./values.ts";

type Mark = "known" | "bad" | "past" | "write" | "doubt" | "none";

/** A value and the ticks at which it stays the same. */
export interface Cell {
  from: number;
  to: number;
  text: string;
  mark: Mark;
}

export interface Lane {
  kind: "line" | "bytecode" | "value" | "byte" | "memory" | "bytes";
  /** The variable, or the end of the address */
  name: string | null;
  cells: Cell[];
}

type Value = Pick<Cell, "text" | "mark">;
const nothing: Value = { text: "", mark: "none" };

/** Joins equal neighbours. Nothing (`null`) separates them. */
export function join(values: readonly (Value | null)[], alone = false): Cell[] {
  const cells: Cell[] = [];
  let open: Cell | null = null;
  values.forEach((value, index) => {
    const same: boolean = value !== null && open?.text === value.text && open.mark === value.mark;
    if (open && same && (!alone || value?.mark === "none")) open.to = index + 1;
    else {
      open = value && { ...value, from: index, to: index + 1 };
      if (open) cells.push(open);
    }
  });
  return cells;
}

/** Shortens a text so that it fits into a cell. */
export function fit(text: string, width: number): string {
  const fits = (short: string) => short.length * 7.2 + 11 <= width;
  if (fits(text)) return text;
  const end = text.slice(-4);
  if (/^0x/.test(text)) return fits(`…${end}`) ? `…${end}` : fits(end) ? end : "";
  const start = `${text.slice(0, 2)} …`;
  return text.includes(" ") && fits(start) ? start : "";
}

/** The question whose answer the lanes show. */
interface Answered {
  write: number;
  label: string;
  place: PlaceView | null;
  format: Format;
}

interface Scene {
  /** One for each place in the window, `null` where ticks are left out */
  facts: readonly (Fact | null)[];
  symbols: boolean;
  /** The tick at which the program trapped */
  trap: number | null;
  label: string | null;
  answered: Answered | null;
}

const lineOf = ({ state }: Fact, symbols: boolean): string => {
  const frame = state.frames[0];
  if (!frame) return "";
  return symbols ? String(frame.line ?? "") : hex(frame.offset, 4);
};

/**
 * Whether the call of the watched variable goes on. A later call of the same
 * function is another one, with other variables.
 */
function sameCall(facts: readonly (Fact | null)[], anchor: number): boolean[] {
  const same = facts.map(() => false);
  for (const direction of [-1, 1]) {
    for (let index = anchor; facts[index]?.called; index += direction) same[index] = true;
  }
  return same;
}

export function lanesOf({ facts, symbols, trap, label, answered }: Scene, now: number): Lane[] {
  const map = (value: (fact: Fact, index: number) => Value) =>
    facts.map((fact, index) => (fact ? value(fact, index) : null));
  const trapped = (fact: Fact) => fact.tick === trap;
  const past = (fact: Fact): boolean => answered !== null && fact.tick > answered.write;

  const lanes: Lane[] = [
    {
      kind: symbols ? "line" : "bytecode",
      name: null,
      cells: join(
        map((fact) => {
          const text = lineOf(fact, symbols);
          return text === "" ? nothing : { text, mark: trapped(fact) ? "bad" : "known" };
        }),
      ),
    },
  ];

  const place = answered?.place ?? null;
  if (answered && place) {
    const { format } = answered;
    lanes.push({
      kind: "value",
      name: answered.label,
      cells: join(
        map((fact) =>
          fact.place ? { text: decode(fact.place, format), mark: past(fact) ? "past" : "known" } : nothing,
        ),
      ),
    });
    const before = facts.find((fact) => fact?.tick === answered.write)?.place;
    const after = facts.find((fact) => fact?.tick === answered.write + 1)?.place;
    if (place.length > 1 && place.length <= 4) {
      for (let byte = 0; byte < place.length; byte += 1) {
        const changed = before?.[byte] !== after?.[byte];
        lanes.push({
          kind: "byte",
          name: `…${hex(place.start + byte).slice(-3)}`,
          cells: join(
            map((fact) => {
              const value = fact.place?.[byte];
              if (value === undefined) return nothing;
              return { text: hexByte(value), mark: changed && past(fact) ? "past" : "known" };
            }),
          ),
        });
      }
    }
  } else {
    const name = answered?.label ?? label;
    const anchors = facts.flatMap((fact, index) =>
      // A call that begins with the write exists only after it.
      fact && (answered ? [0, 1].includes(fact.tick - answered.write) || index === facts.length - 1 : fact.tick === now)
        ? [index]
        : [],
    );
    const same = anchors.map((anchor) => sameCall(facts, anchor));
    lanes.push({
      kind: "value",
      name,
      cells: join(
        map((fact, index) => {
          const { row } = fact;
          if (!row || row.missing || !same.some((call) => call[index])) return nothing;
          if (uncertain(row)) return { text: row.head, mark: "doubt" };
          return { text: row.head, mark: row.outside ? "bad" : past(fact) ? "past" : "known" };
        }),
      ),
    });
  }

  const access = (text: (fact: Fact, length: number) => string) =>
    join(
      map((fact) => {
        const found = fact.state.access;
        if (!found) return nothing;
        return {
          text: text(fact, found.length),
          mark: trapped(fact) ? "bad" : found.write ? "write" : "known",
        };
      }),
      true,
    );
  lanes.push({ kind: "memory", name: null, cells: access(({ state }) => hex(state.access?.start ?? 0)) });
  if (!place || place.length === 1 || place.length > 4) {
    const cells = access(({ bytes }, length) => (bytes ? hexBytes(bytes) : `${String(length)} B`));
    lanes.push({ kind: "bytes", name: null, cells });
  }
  return lanes;
}

/** The numbers above the lanes: how far each tick is from the one that counts. */
export function distances(
  ticks: readonly (number | null)[],
  cut: number | null,
  now: number,
  answered: { write: number; asked: number } | null,
): (number | "now" | "asked" | null)[] {
  return ticks.map((tick, index) => {
    if (tick === null) return null;
    if (tick === now) return "now";
    const zero = answered ? (cut !== null && index > cut ? answered.asked : answered.write) : now;
    return tick === zero ? "asked" : tick - zero;
  });
}
