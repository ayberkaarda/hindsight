import { useSyncExternalStore } from "react";

/** A value that components can watch. */
export class Store<S> {
  private readonly watchers = new Set<() => void>();
  constructor(private state: S) {}

  readonly get = (): S => this.state;

  readonly subscribe = (watcher: () => void): (() => void) => {
    this.watchers.add(watcher);
    return () => this.watchers.delete(watcher);
  };

  protected set(change: Partial<S>): void {
    this.state = { ...this.state, ...change };
    for (const watcher of this.watchers) watcher();
  }
}

/** A part of the state. `select` must return the same object for the same state. */
export function useStore<S, T>(store: Store<S>, select: (state: S) => T): T {
  return useSyncExternalStore(store.subscribe, () => select(store.get()));
}
