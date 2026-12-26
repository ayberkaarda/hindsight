import type { Reader } from "../api/reader.ts";
import type { AccessView } from "../bindings/AccessView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { PlaceView } from "../bindings/PlaceView.ts";
import type { StateView } from "../bindings/StateView.ts";
import { readBytes, readRow } from "./facts.ts";
import type { Answer, AnswerPlace } from "./trail.ts";
import { compare, decode, uncertain } from "./values.ts";

/** Most bytes that are compared as one value */
const mostBytes = 8;
const pointer = 4;

const align = (address: number): number => address - (address % pointer);
const short = ({ start, length }: PlaceView | AccessView): PlaceView => ({ start, length: Math.min(length, mostBytes) });

/** The bytes to compare before and after a write: the value itself, or what was written of a large one. */
export function answerPlace(place: PlaceView | null, write: StateView): AnswerPlace | null {
  if (place && place.length <= mostBytes) return { ...place, whole: true };
  return write.access?.write ? { ...short(write.access), whole: false } : null;
}

/** The value before and after a write. */
export interface Change {
  before: { text: string; changed: boolean }[];
  after: { text: string; changed: boolean }[];
  /** Twelve bytes around the first written one, after the write */
  strip: { start: number; bytes: number[] } | null;
}

export async function readChange(
  reader: Reader,
  overview: Overview,
  write: StateView,
  { place, format, frame, label, written }: Answer,
  signal: AbortSignal,
): Promise<Change | null> {
  const after = await reader.state(Math.min(write.tick + 1, overview.end), signal);
  const value = async (state: StateView): Promise<string | null> => {
    if (place) {
      const bytes = await readBytes(reader, overview, state.tick, place, signal);
      return bytes && decode(bytes, format);
    }
    const row = frame && (await readRow(reader, state, label, frame, signal));
    // The write itself makes the value certain.
    return row && !row.missing && (state === after || !uncertain(row)) ? row.head : null;
  };
  const texts = [await value(write), await value(after)] as const;
  const start = written && Math.max(0, align(written.start) - pointer);
  const bytes = start === null ? null : await readBytes(reader, overview, after.tick, { start, length: 12 }, signal);
  if (texts[1] === null) return null;
  return {
    before: compare(texts[1], texts[0] ?? ""),
    after: compare(texts[0] ?? "", texts[1]),
    strip: start !== null && bytes ? { start, bytes } : null,
  };
}
