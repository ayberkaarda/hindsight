import { RequestError } from "../api/client.ts";
import type { Reader } from "../api/reader.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { PlaceView } from "../bindings/PlaceView.ts";
import type { StateView } from "../bindings/StateView.ts";
import { parseBytes } from "../format.ts";
import { findFrame, type FrameId } from "./frames.ts";
import { findRow, type Row } from "./values.ts";

/** What the lanes show of one tick. */
export interface Fact {
  tick: number;
  state: StateView;
  /** What the next instruction reads or writes */
  bytes: number[] | null;
  /** Whether the call of the watched variable is being executed */
  called: boolean;
  /** The watched variable */
  row: Row | null;
  /** The watched bytes */
  place: number[] | null;
}

/** A variable of a call, or bytes in the memory. */
export type Watch = { kind: "row"; label: string; frame: FrameId } | { kind: "place"; place: PlaceView };

/** Longer accesses are shown by their length only. */
const mostBytes = 8;

/** Bytes, or nothing if they are outside of the memory at that tick. */
export async function readBytes(
  reader: Reader,
  overview: Overview,
  tick: number,
  { start, length }: PlaceView,
  signal?: AbortSignal,
): Promise<number[] | null> {
  // The memory never becomes smaller, so its size at the end is the limit.
  if (start + length > overview.memory) return null;
  try {
    return parseBytes((await reader.memory(tick, start, length, signal)).bytes);
  } catch (error) {
    if (error instanceof RequestError && error.code === "outside_memory") return null;
    throw error;
  }
}

/** The value of a variable at another tick of the same call. */
export async function readRow(
  reader: Reader,
  state: StateView,
  label: string,
  frame: FrameId,
  signal?: AbortSignal,
): Promise<Row | null> {
  const index = findFrame(state, frame);
  if (index < 0) return null;
  return findRow(await reader.variables(state.tick, index, signal), label);
}

export async function readFact(
  reader: Reader,
  overview: Overview,
  tick: number,
  watch: Watch | null,
  signal: AbortSignal,
): Promise<Fact> {
  const state = await reader.state(tick, signal);
  const { access } = state;
  const fact: Fact = { tick, state, bytes: null, called: false, row: null, place: null };
  // A write shows what is there after it.
  const settled = access?.write ? tick + 1 : tick;
  if (access && access.length <= mostBytes && settled <= overview.end) {
    fact.bytes = await readBytes(reader, overview, settled, access, signal);
  }
  if (watch?.kind === "place") fact.place = await readBytes(reader, overview, tick, watch.place, signal);
  else if (watch) {
    fact.called = findFrame(state, watch.frame) >= 0;
    fact.row = await readRow(reader, state, watch.label, watch.frame, signal);
  }
  return fact;
}
