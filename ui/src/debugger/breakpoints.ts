import { z } from "zod";
import { RequestError } from "../api/client.ts";
import type { Breakpoint } from "../bindings/Breakpoint.ts";
import type { Overview } from "../bindings/Overview.ts";

const shape = z.array(z.object({ file: z.string(), line: z.number().int().positive() }));

type Recorded = Pick<Overview, "name" | "end" | "files">;

/** A short number for a text, the same one every time */
const digest = (text: string): string =>
  Array.from(text).reduce((sum, letter) => Math.imul(sum ^ (letter.codePointAt(0) ?? 0), 16777619) >>> 0, 2166136261).toString(16);

/** Many programs are called main.wasm, so the name alone does not tell them apart. */
const key = ({ name, end, files }: Recorded): string =>
  `hindsight.breakpoints.${name}.${String(end)}.${digest(files.map(({ path }) => path).join("\n"))}`;

/** The breakpoints of a recording that this browser remembers. */
export function loadBreakpoints(recording: Recorded): Breakpoint[] {
  try {
    const stored = shape.parse(JSON.parse(localStorage.getItem(key(recording)) ?? "[]"));
    return stored.filter(({ file }) => recording.files.some(({ path }) => path === file));
  } catch {
    // Something else wrote this entry. The next change replaces it.
    return [];
  }
}

export function storeBreakpoints(recording: Recorded, breakpoints: readonly Breakpoint[]): void {
  try {
    localStorage.setItem(key(recording), JSON.stringify(breakpoints));
  } catch {
    // Without room in the storage they last as long as the page.
  }
}

/** The breakpoints without the one that made a run fail, or nothing if none did. */
export function withoutRefused(breakpoints: readonly Breakpoint[], error: unknown): Breakpoint[] | null {
  if (!(error instanceof RequestError) || error.code !== "no_code") return null;
  const { file, line } = error.details;
  const left = breakpoints.filter((point) => point.file !== file || String(point.line) !== line);
  return left.length < breakpoints.length ? left : null;
}

export function toggle(breakpoints: readonly Breakpoint[], file: string, line: number): Breakpoint[] {
  const others = breakpoints.filter((point) => point.file !== file || point.line !== line);
  return others.length < breakpoints.length ? others : [...others, { file, line }];
}
