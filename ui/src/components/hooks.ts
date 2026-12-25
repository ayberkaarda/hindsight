import { useEffect, useRef, useState, type RefObject } from "react";
import { RequestError } from "../api/client.ts";
import type { Reader } from "../api/reader.ts";
import type { InternalsView } from "../bindings/InternalsView.ts";
import type { SourceView } from "../bindings/SourceView.ts";
import { readDistances } from "../debugger/code.ts";
import type { Moment } from "../debugger/debugger.ts";
import { useDebugger } from "./context.ts";

/** Whether something is behind for longer than a moment. A short wait must not flicker. */
export function useLag(behind: boolean, patience = 60): boolean {
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(
      () => {
        setLate(behind);
      },
      behind ? patience : 0,
    );
    return () => {
      clearTimeout(timer);
    };
  }, [behind, patience]);
  return behind && late;
}

/**
 * The answer to a question that depends on `key`. The one before stays until
 * the new one is there. A question that is no longer needed is aborted.
 */
export function useAnswer<T>(
  key: string | null,
  ask: (reader: Reader, signal: AbortSignal) => Promise<T>,
): { key: string; value: T | null; error: RequestError | null } | null {
  const { reader } = useDebugger();
  const [answer, setAnswer] = useState<{ key: string; value: T | null; error: RequestError | null } | null>(null);
  const latest = useRef(ask);
  useEffect(() => {
    latest.current = ask;
  });
  useEffect(() => {
    if (key === null) return;
    const abort = new AbortController();
    latest.current(reader, abort.signal).then(
      (value) => {
        if (!abort.signal.aborted) setAnswer({ key, value, error: null });
      },
      (error: unknown) => {
        if (abort.signal.aborted) return;
        if (!(error instanceof RequestError)) throw error;
        setAnswer({ key, value: null, error });
      },
    );
    return () => {
      abort.abort();
    };
  }, [key, reader]);
  return key === null ? null : answer;
}

/** The text of a source file, or why there is none. */
export type Source =
  | { kind: "none" }
  | { kind: "waiting" }
  | { kind: "missing"; path: string }
  | { kind: "failed"; error: RequestError }
  | { kind: "text"; view: SourceView; number: number };

export function useSource(file: number | null): Source {
  const { overview } = useDebugger().get();
  const known = file === null ? undefined : overview.files[file];
  const key = known?.available ? String(file) : null;
  const answer = useAnswer(key, (reader, signal) => reader.source(file ?? 0, signal));
  if (file === null || !known) return { kind: "none" };
  if (!known.available) return { kind: "missing", path: known.path };
  if (answer?.key === key && answer.error) {
    // The file can disappear while the server runs.
    if (answer.error.code === "no_source") return { kind: "missing", path: known.path };
    return { kind: "failed", error: answer.error };
  }
  if (!answer?.value || answer.key !== key) return { kind: "waiting" };
  return { kind: "text", view: answer.value, number: file };
}

/** The width of an element, for texts that have to fit. */
export function useWidth(element: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useEffect(() => {
    if (!element.current) return;
    const observer = new ResizeObserver(([entry]) => {
      setWidth(entry?.contentRect.width ?? 0);
    });
    observer.observe(element.current);
    return () => {
      observer.disconnect();
    };
  }, [element]);
  return width;
}

export function useWindowWidth(): number {
  const [width, setWidth] = useState(innerWidth);
  useEffect(() => {
    const change = () => {
      setWidth(innerWidth);
    };
    addEventListener("resize", change);
    return () => {
      removeEventListener("resize", change);
    };
  }, []);
  return width;
}

/** The code of a function, all of it from the same tick. */
export interface Shown {
  moment: Moment;
  view: InternalsView;
  /** Ticks from now to each instruction */
  distances: ReadonlyMap<string, number>;
}

/** The code of the chosen function. The one before stays until the new one is there. */
export function useInternals(moment: Moment | null): {
  shown: Shown | null;
  /** Whether `shown` belongs to an earlier moment */
  late: boolean;
  error: RequestError | null;
} {
  const { overview } = useDebugger().get();
  // Nothing runs any more after the program returned.
  const key = moment?.state.frames[moment.frame] ? `${String(moment.state.tick)}/${String(moment.frame)}` : null;
  const code = useAnswer(key, async (reader, signal) => {
    if (!moment) return null;
    const view = await reader.internals(moment.state.tick, moment.frame, signal);
    return { moment, view };
  });
  const distances = useAnswer(key, (reader, signal) =>
    moment ? readDistances(reader, moment.state, moment.frame, overview.end, signal) : Promise.resolve(null),
  );
  const near = (distances?.key === code?.key ? distances?.value : null) ?? new Map<string, number>();
  const shown = code?.value ? { ...code.value, distances: near } : null;
  const error = [code, distances].find((answer) => answer?.key === key && answer.error)?.error ?? null;
  return { shown, late: key !== null && code?.key !== key, error };
}
