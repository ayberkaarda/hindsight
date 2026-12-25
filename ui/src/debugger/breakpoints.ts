import { z } from "zod";
import type { Breakpoint } from "../bindings/Breakpoint.ts";

const shape = z.array(z.object({ file: z.string(), line: z.number().int().positive() })).max(1000);
const key = (recording: string): string => `hindsight.breakpoints.${recording}`;

/** The breakpoints of a recording that this browser remembers. */
export function loadBreakpoints(recording: string, files: readonly string[]): Breakpoint[] {
  try {
    const stored = shape.parse(JSON.parse(localStorage.getItem(key(recording)) ?? "[]"));
    return stored.filter(({ file }) => files.includes(file));
  } catch {
    // Something else wrote this entry. The next change replaces it.
    return [];
  }
}

export function storeBreakpoints(recording: string, breakpoints: readonly Breakpoint[]): void {
  localStorage.setItem(key(recording), JSON.stringify(breakpoints));
}

export function toggle(breakpoints: readonly Breakpoint[], file: string, line: number): Breakpoint[] {
  const others = breakpoints.filter((point) => point.file !== file || point.line !== line);
  return others.length < breakpoints.length ? others : [...others, { file, line }];
}
