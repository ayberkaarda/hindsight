import type { Reader } from "../api/reader.ts";
import type { CodeView } from "../bindings/CodeView.ts";
import type { StateView } from "../bindings/StateView.ts";
import { frameId, findFrame } from "./frames.ts";
import { uncertain, type Row } from "./values.ts";

/** Ticks before and after the current one that are looked at */
const reach = 24;

const place = (offset: number, text: string): string => `${String(offset)} ${text}`;

/** How far away each instruction around a tick runs, by its offset and text. */
export async function readDistances(
  reader: Reader,
  now: StateView,
  index: number,
  end: number,
  signal: AbortSignal,
): Promise<Map<string, number>> {
  const found = new Map<string, number>();
  const wanted = frameId(now, index);
  // The nearest tick counts, so go outwards from the current one.
  for (let away = 0; away <= reach && wanted; away += 1) {
    for (const distance of away === 0 ? [0] : [-away, away]) {
      const tick = now.tick + distance;
      if (tick < 0 || tick > end) continue;
      const state = await reader.state(tick, signal);
      const at = findFrame(state, wanted);
      const frame = state.frames[at];
      // A frame that waits for a call does not run at this tick.
      if (!frame || (at > 0 && distance !== 0)) continue;
      const key = place(frame.offset, frame.instruction);
      if (!found.has(key)) found.set(key, distance);
    }
  }
  return found;
}

export const distanceOf = (distances: ReadonlyMap<string, number>, { offset, text }: CodeView): number | null =>
  distances.get(place(offset, text)) ?? null;

/** Position in the machine code and the instruction, as in ` 11a  mov r9d, r8d`. */
export function machineParts(text: string): { at: string; instruction: string } {
  const [, at = "", instruction = text] = /^\s*([0-9a-f]+)\s+(.*)$/.exec(text) ?? [];
  // The disassembler writes the targets of jumps with all sixteen digits.
  return { at: at.padStart(3, "0"), instruction: instruction.replace(/0x0{6,}([0-9A-F]+)\b/g, (_, digits: string) => `0x${digits.toLowerCase()}`) };
}

/** Certain values of variables that a line of source uses, for the end of that line. */
export function valuesInLine(line: string, rows: readonly Row[]): { label: string; head: string }[] {
  const words = new Set(line.match(/[A-Za-z_]\w*/g) ?? []);
  return rows
    .filter(({ depth, label, missing, hidden, head }) => depth === 0 && !missing && !hidden && head !== "" && words.has(label))
    .filter((row) => row.head.length <= 24 && !uncertain(row))
    .slice(0, 3);
}
