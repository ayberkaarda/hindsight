import { createContext, useContext } from "react";
import { Debugger, type State } from "../debugger/debugger.ts";
import { useStore } from "../debugger/store.ts";

export const DebuggerContext = createContext<Debugger | null>(null);

export function useDebugger(): Debugger {
  const found = useContext(DebuggerContext);
  if (!found) throw new Error("there is no debugger around this component");
  return found;
}

/** Watches a part of the state. */
export const useDebuggerState = <T>(select: (state: State) => T): T => useStore(useDebugger(), select);
