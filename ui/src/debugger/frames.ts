import type { FrameView } from "../bindings/FrameView.ts";
import type { StateView } from "../bindings/StateView.ts";

/** Names a call independently of what it calls, so it can be found at another tick. */
export interface FrameId {
  /** 1 for the outermost call of the module */
  level: number;
  /** Inlined functions between it and that call */
  inner: number;
  function: string;
}

export function frameId(state: StateView, index: number): FrameId | null {
  const frame = state.frames[index];
  if (!frame) return null;
  const called = state.frames.slice(0, index).filter(({ inlined }) => !inlined).length;
  const inner = state.frames.slice(index).findIndex(({ inlined }) => !inlined);
  return { level: state.depth - called, inner, function: frame.function };
}

/** The position of a call at another tick, or -1 if it is not being executed there. */
export function findFrame(state: StateView, wanted: FrameId): number {
  return state.frames.findIndex((frame, index) => {
    if (frame.function !== wanted.function) return false;
    const found = frameId(state, index);
    return found?.level === wanted.level && found.inner === wanted.inner;
  });
}

/** Outer calls that the server left out. */
export const omittedFrames = (state: StateView): number =>
  state.depth - state.frames.filter(({ inlined }) => !inlined).length;

/** A function without a name is called `function 21` by the server. */
export const numberedFunction = (frame: Pick<FrameView, "function">): string | null =>
  /^function (\d+)$/.exec(frame.function)?.[1] ?? null;
