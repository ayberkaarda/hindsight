import { RequestError } from "../api/client.ts";
import type { Reader } from "../api/reader.ts";
import type { Action } from "../bindings/Action.ts";
import type { Breakpoint } from "../bindings/Breakpoint.ts";
import type { JumpView } from "../bindings/JumpView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { ProfileView } from "../bindings/ProfileView.ts";
import type { Progress } from "../bindings/Progress.ts";
import type { StateView } from "../bindings/StateView.ts";
import type { Step } from "../bindings/Step.ts";
import type { Subject } from "../bindings/Subject.ts";
import type { VariableView } from "../bindings/VariableView.ts";
import type { MessageKey, Values } from "../i18n/index.ts";
import { hex } from "../format.ts";
import { answerPlace } from "./answer.ts";
import { loadBreakpoints, storeBreakpoints, toggle } from "./breakpoints.ts";
import { frameId } from "./frames.ts";
import { Latest } from "./latest.ts";
import { Store } from "./store.ts";
import { extend, noTrail, stopAt, stopHere, type Trail } from "./trail.ts";
import { choose, formatOf, rowsOf, type Row } from "./values.ts";

/** The program at a tick, with the variables of the chosen function. */
export interface Moment {
  state: StateView;
  frame: number;
  variables: VariableView[];
}

/** What a question looks for. */
export interface Asked {
  label: string;
  subject: Subject;
  /** The known value and its type, to write the bytes in the same way */
  head: string;
  ty: string | null;
}

export interface Query {
  from: number;
  action: Action;
  /** The value in question. Nothing for a run or a step. */
  asked: Asked | null;
  progress: Progress;
}

export interface Note {
  key: MessageKey;
  values: Values;
  /** The question that was cancelled */
  again: Query | null;
}

/** The bytes that the memory panel shows and those that are chosen in it. */
export interface MemoryRange {
  top: number;
  start: number;
  length: 1 | 4;
}

export interface State {
  overview: Overview;
  profile: ProfileView | null;
  view: "about" | "debug" | "internals";
  /** Where the user wants to be. The panels follow as soon as they can. */
  position: number;
  /** The last state, which tells how the program ended */
  ending: StateView | null;
  /** What the panels show */
  moment: Moment | null;
  /** The variable whose value the lanes show */
  selected: string | null;
  folds: Readonly<Record<string, boolean>>;
  memory: MemoryRange | null;
  trail: Trail;
  query: Query | null;
  note: Note | null;
  breakpoints: readonly Breakpoint[];
  /** The last change of a breakpoint, for those who cannot see it */
  changed: { line: number; on: boolean } | null;
  keys: boolean;
}

/** Size of the part of the memory that is shown */
export const memoryBytes = 128;
const profileParts = 700;

/** A question that is answered faster is not announced. */
const quick = 150;
const pollEvery = 100;

/** The state of the interface and everything that can change it. */
export class Debugger extends Store<State> {
  private readonly loader = new Latest<number>((frame) => this.load(frame));
  private running: { id: string; abort: AbortController; asks: boolean } | null = null;

  constructor(
    readonly reader: Reader,
    overview: Overview,
  ) {
    const files = overview.files.map(({ path }) => path);
    super({
      overview,
      profile: null,
      view: "about",
      position: overview.end,
      ending: null,
      moment: null,
      selected: null,
      folds: {},
      memory: null,
      trail: noTrail,
      query: null,
      note: null,
      breakpoints: loadBreakpoints(overview.name, files),
      changed: null,
      keys: false,
    });
  }

  /** Loads what the first screen needs. */
  start(): void {
    this.loader.push(0);
    const { end } = this.get().overview;
    this.reader.profile(end, profileParts).then((profile) => {
      this.set({ profile });
    }, this.fail);
  }

  private readonly fail = (error: unknown): void => {
    if (!(error instanceof RequestError)) throw error;
    const { messageKey, details } = error;
    this.set({ note: { key: messageKey, values: details, again: null } });
  };

  private async load(frame: number): Promise<void> {
    const tick = this.get().position;
    try {
      const state = await this.reader.state(tick);
      const variables = state.frames[frame] ? await this.reader.variables(tick, frame) : [];
      const { overview, ending } = this.get();
      this.set({ moment: { state, frame, variables }, ending: tick === overview.end ? state : ending });
    } catch (error) {
      this.fail(error);
    }
  }

  /** The tick at which the program failed. */
  crash(): number | null {
    const { outcome, end } = this.get().overview;
    return outcome?.kind === "trapped" ? end : null;
  }

  /** Whether the panels show the position. */
  settled(): Moment | null {
    const { moment, position } = this.get();
    return moment?.state.tick === position ? moment : null;
  }

  move(tick: number, change: Partial<State> = {}): void {
    this.stop();
    const position = Math.max(0, Math.min(this.get().overview.end, tick));
    this.set({ position, note: null, ...change });
    this.loader.push(0);
  }

  moveBy(ticks: number): void {
    this.move(this.get().position + ticks);
  }

  chooseFrame(frame: number): void {
    if (this.settled()) this.loader.push(frame);
  }

  select(selected: string): void {
    this.set({ selected });
  }

  fold(label: string, open: boolean): void {
    this.set({ folds: { ...this.get().folds, [label]: open } });
  }

  show(view: State["view"]): void {
    this.set({ view });
  }

  toggleInternals(): void {
    this.show(this.get().view === "internals" ? "debug" : "internals");
  }

  showKeys(keys: boolean): void {
    this.set({ keys });
  }

  closeNote(): void {
    this.set({ note: null });
  }

  toggleMemory(): void {
    const { memory, view } = this.get();
    if (memory && view === "debug") this.set({ memory: null });
    else {
      // What the next instruction uses, or else the bytes of the chosen variable
      const inside = [this.settled()?.state.access, this.chosen()?.place].find(
        (place) => place && place.start < this.get().overview.memory,
      );
      const start = inside?.start ?? 0;
      this.set({ memory: memory ?? this.around(start, 4), view: "debug" });
    }
  }

  private around(start: number, length: 1 | 4): MemoryRange {
    const last = Math.max(0, this.get().overview.memory - memoryBytes);
    return { top: Math.min(last, start - (start % 16)), start, length };
  }

  /** Shows an address at the top of the memory panel. */
  goToMemory(start: number): void {
    this.set({ memory: this.around(start, this.get().memory?.length ?? 4) });
  }

  changeMemory(change: Partial<MemoryRange>): void {
    const { memory, overview } = this.get();
    if (!memory) return;
    const next = { ...memory, ...change };
    const last = Math.max(0, overview.memory - memoryBytes);
    next.top = Math.max(0, Math.min(last, next.top));
    next.start = Math.max(0, Math.min(overview.memory - next.length, next.start));
    this.set({ memory: next });
  }

  goTo(index: number): void {
    const { trail } = this.get();
    const stop = trail.stops[index];
    if (!stop) return;
    this.move(stop.tick, { trail: { ...trail, at: index } });
  }

  /** One stop back or forward. After moving away by hand, back leads to the last stop. */
  jump(by: -1 | 1): void {
    const { trail, position } = this.get();
    this.goTo(by < 0 && stopHere(trail, position) < 0 ? trail.at : trail.at + by);
  }

  breakpoint(file: string, line: number, code: readonly number[]): void {
    if (!code.includes(line)) {
      this.set({ note: { key: "note.noCode", values: { line: String(line) }, again: null } });
      return;
    }
    const breakpoints = toggle(this.get().breakpoints, file, line);
    storeBreakpoints(this.get().overview.name, breakpoints);
    this.set({ breakpoints, changed: { line, on: breakpoints.length > this.get().breakpoints.length } });
  }

  /** The line that the key for a question means. */
  chosen(): Row | null {
    const { moment, folds, selected } = this.get();
    if (!moment) return null;
    const { access, tick } = moment.state;
    return choose(rowsOf(moment.variables, folds), selected, tick === this.crash() && access ? access.start : null);
  }

  /** Asks about the bytes in the memory panel, or else about the chosen variable. */
  askChosen(): void {
    const { memory, view } = this.get();
    if (memory && view === "debug") this.askMemory();
    else {
      const row = this.chosen();
      if (row) this.askRow(row);
    }
  }

  askMemory(): void {
    const { memory } = this.get();
    if (!memory) return;
    const { start, length } = memory;
    const subject: Subject = { kind: "memory", start, length };
    const head = length === 4 ? "0x" : "";
    void this.ask({ label: hex(start), subject, head, ty: null });
  }

  askRow({ label, subject, head, ty }: Row): void {
    this.select(label);
    if (subject) void this.ask({ label, subject, head, ty });
  }

  private async ask(asked: Asked): Promise<void> {
    const moment = this.settled();
    if (!moment) return;
    const from = moment.state;
    const started = performance.now();
    const found = await this.question({ kind: "ask", subject: asked.subject, direction: "back" }, asked);
    if (!found) return;
    if (found.tick === null) {
      this.set({ note: { key: "note.neverWritten", values: { label: asked.label }, again: null } });
      return;
    }
    const milliseconds = performance.now() - started;
    try {
      const state = await this.reader.state(found.tick);
      const place = answerPlace(found.place, state);
      const { subject, label } = asked;
      const stop = stopAt(state, "answer", {
        label,
        asked: from.tick,
        frame: "frame" in subject ? frameId(from, subject.frame) : null,
        place,
        // Only the place of the value itself has the form of the value.
        format: place && !place.whole ? "bytes" : formatOf(asked.head, asked.ty, place?.length ?? 0),
        written: state.access?.write ? state.access : null,
        replayed: found.replayed,
        skipped: found.skipped,
        milliseconds,
      });
      const trail = extend(this.get().trail, from, from.tick === this.crash(), stop);
      const memory = this.get().memory && place ? this.around(place.start, place.length === 1 ? 1 : 4) : null;
      this.move(found.tick, { trail, ...(memory && { memory }) });
    } catch (error) {
      this.fail(error);
    }
  }

  async step(step: Step): Promise<void> {
    // A key that is held down must not fill a queue.
    if (this.running && !this.running.asks) return;
    this.stop();
    const { overview, breakpoints, position } = this.get();
    const back = step.endsWith("Back");
    const runs = step === "run" || step === "runBack";
    // Without debug information there are only instructions.
    if (!overview.symbols && step.startsWith("into")) {
      this.moveBy(back ? -1 : 1);
      return;
    }
    const way = overview.symbols || !step.startsWith("line") ? step : back ? "instructionBack" : "instruction";
    const found = await this.question({ kind: "step", step: way, breakpoints: runs ? [...breakpoints] : [] }, null, position);
    if (!found) return;
    if (found.tick === null) {
      const key = step.startsWith("out") ? "note.noCall" : back ? "note.noLineBefore" : "note.noLineAfter";
      this.set({ note: { key, values: {}, again: null } });
      return;
    }
    this.move(found.tick);
    if (found.reached === "found") return;
    const start = found.reached === "start";
    const none = breakpoints.length === 0;
    const key = start
      ? none
        ? "note.startWithoutBreakpoints"
        : "note.startWithoutHit"
      : none
        ? "note.endWithoutBreakpoints"
        : "note.endWithoutHit";
    this.set({ note: { key, values: {}, again: null } });
  }

  /** Sends a question and tells how far it is. Nothing if it was cancelled or failed. */
  private async question(
    action: Action,
    asked: Asked | null,
    from = this.get().position,
  ): Promise<JumpView | null> {
    this.stop();
    const abort = new AbortController();
    const id = crypto.randomUUID();
    this.running = { id, abort, asks: asked !== null };
    const query: Query = { from, action, asked, progress: { done: 0, total: 0 } };
    this.set({ note: null });
    const timer = setTimeout(() => {
      this.set({ query });
      void this.follow(id, abort.signal);
    }, quick);
    try {
      return await this.reader.jump(id, from, action, abort.signal);
    } catch (error) {
      if (!abort.signal.aborted) this.fail(error);
      return null;
    } finally {
      clearTimeout(timer);
      // Another question may have taken its place.
      if (this.answering(id)) {
        this.running = null;
        this.set({ query: null });
        abort.abort();
      }
    }
  }

  private async follow(id: string, signal: AbortSignal): Promise<void> {
    while (!signal.aborted) {
      try {
        const progress = await this.reader.progress(id, signal);
        const { query } = this.get();
        if (query && this.answering(id) && progress.total > 0) this.set({ query: { ...query, progress } });
      } catch {
        // The question itself reports what is wrong.
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, pollEvery));
    }
  }

  private answering(id: string): boolean {
    return this.running?.id === id;
  }

  private stop(): void {
    if (!this.running) return;
    this.running.abort.abort();
    this.running = null;
    this.set({ query: null });
  }

  cancel(): void {
    const { query } = this.get();
    if (!this.running) return;
    this.stop();
    if (!query) return;
    const { done, total } = query.progress;
    this.set({ note: { key: total > 0 ? "note.cancelled" : "note.cancelledEarly", values: { done, total }, again: query } });
  }

  /** Repeats a question that was cancelled. */
  again({ asked, action }: Query): void {
    if (asked) void this.ask(asked);
    else if (action.kind === "step") void this.step(action.step);
  }

  /** Leaves the innermost thing that is open. */
  escape(): void {
    const { view, trail, memory, position } = this.get();
    if (this.running) this.cancel();
    else if (view !== "debug") this.show("debug");
    else if (trail.stops.length > 0 && stopHere(trail, position) !== 0) this.goTo(0);
    else if (memory) this.set({ memory: null });
  }
}
