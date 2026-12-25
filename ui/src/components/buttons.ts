import { useLayoutEffect, useRef, type RefObject } from "react";

/** What a button does. One that cannot be used now keeps the focus, which a disabled one would lose. */
export const usable = (can: boolean, run: () => void): { onClick: () => void } | { "aria-disabled": true } =>
  can ? { onClick: run } : { "aria-disabled": true };

/** Moves the focus to the title when an element with the focus goes away. Else it would fall to the start of the page. */
export function useLeaving<T extends HTMLElement>(): RefObject<T | null> {
  const element = useRef<T>(null);
  useLayoutEffect(() => {
    const { current } = element;
    return () => {
      if (!current?.contains(document.activeElement)) return;
      queueMicrotask(() => {
        document.querySelector("h1")?.focus({ preventScroll: true });
      });
    };
  }, []);
  return element;
}
