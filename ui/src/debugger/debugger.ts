import { RequestError } from "../api/client.ts";
import type { Reader } from "../api/reader.ts";
import type { Action } from "../bindings/Action.ts";
import type { Breakpoint } from "../bindings/Breakpoint.ts";
import type { FormView } from "../bindings/FormView.ts";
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
import { loadBreakpoints, storeBreakpoints, toggle, withoutRefused } from "./breakpoints.ts";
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
  /** How to write the bytes before and after the write */
  form: FormView;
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
  /** What the user can do about it */
  again: { text: MessageKey; run: () => void } | null;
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
  profileFailed: boolean;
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

const noRows: readonly Row[] = [];

/** A question that is answered faster is not announced. */
const quick = 150;
const pollEvery = 100;

/** The state of the interface and everything that can change it. */
export class Debugger extends Store<State> {
  private readonly loader = new Latest<number>((frame) => this.load(frame));
  private running: { id: string; abort: AbortController; asks: boolean } | null = null;
  /** A question that waits until the panels show the position */
  private wish: (() => void) | null = null;
  private listed: Pick<Moment, "variables"> & Pick<State, "folds"> & { rows: readonly Row[] } | null = null;
  /** Counts the moves, to know whether the user is still where a request began */
  private moves = 0;

  constructor(
    readonly reader: Reader,
    overview: Overview,
  ) {
    super({
      overview,
      profile: null,
      profileFailed: false,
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
      breakpoints: loadBreakpoints(overview),
      changed: null,
      keys: false,
    });
  }

  /** Loads what the first screen needs. */
  start(): void {
    this.loader.push(0);
    this.loadProfile();
  }

  private loadProfile(): void {
    this.set({ profileFailed: false });
    this.reader.profile(this.get().overview.end, profileParts).then(
      (profile) => {
        this.set({ profile });
      },
      (error: unknown) => {
        this.set({ profileFailed: true });
        this.fail(error, true);
      },
    );
  }

  /** Loads everything again that is missing. */
  private readonly retry = (): void => {
    this.set({ note: null });
    if (!this.settled()) this.loader.push(0);
    if (this.get().profileFailed) this.loadProfile();
  };

  private fail(error: unknown, loading = false): void {
    if (!(error instanceof RequestError)) throw error;
    const { messageKey, details } = error;
    this.say(messageKey, details, loading ? { text: "tool.retry", run: this.retry } : null);
  }

  private say(key: MessageKey, values: Values = {}, again: Note["again"] = null): void {
    this.set({ note: { key, values, again } });
  }

  private async load(frame: number): Promise<void> {
    const tick = this.get().position;
    const { moves } = this;
    try {
      const state = await this.reader.state(tick);
      const variables = state.frames[frame] ? await this.reader.variables(tick, frame) : [];
      const { overview, ending } = this.get();
      this.set({ moment: { state, frame, variables }, ending: tick === overview.end ? state : ending });
    } catch (error) {
      // Nobody waits any more for a tick that the user has left.
      if (error instanceof RequestError && moves !== this.moves) return;
      this.wish = null;
      this.fail(error, true);
    }
    if (!this.settled()) return;
    const { wish } = this;
    this.wish = null;
    wish?.();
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

  /** Whether no function runs any more, because the program returned. */
  ended(): boolean {
    const { ending, position, overview } = this.get();
    return position === overview.end && ending?.frames.length === 0;
  }

  /** Does something with the panels, as soon as they show the position. */
  private whenSettled(wish: () => void): void {
    if (this.settled()) {
      wish();
      return;
    }
    this.wish = wish;
    this.loader.push(0);
  }

  move(tick: number, change: Partial<State> = {}): void {
    this.stop();
    this.wish = null;
    this.moves += 1;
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
    if (this.get().profileFailed) this.loadProfile();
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

  /** Bytes with their line at the top. The last ones move up if they would end outside of the memory. */
  private around(address: number, length: 1 | 4, size = this.get().overview.memory): MemoryRange {
    const start = Math.max(0, Math.min(size - length, address));
    return { top: Math.max(0, Math.min(size - memoryBytes, start - (start % 16))), start, length };
  }

  /** Shows an address at the top of the memory panel. `size` is that of the memory at this tick. */
  goToMemory(address: number, size: number): void {
    this.set({ memory: this.around(address, this.get().memory?.length ?? 4, size) });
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
    const breakpoints = toggle(this.get().breakpoints, file, line);
    const on = breakpoints.length > this.get().breakpoints.length;
    if (on && !code.includes(line)) {
      this.say("note.noCode", { line: String(line) });
      return;
    }
    this.keepBreakpoints(breakpoints);
    this.set({ changed: { line, on } });
  }

  private keepBreakpoints(breakpoints: readonly Breakpoint[]): void {
    this.set({ breakpoints });
    storeBreakpoints(this.get().overview, breakpoints);
  }

  /** The lines of the list of variables. */
  rows(): readonly Row[] {
    const { moment, folds } = this.get();
    if (!moment) return noRows;
    // Several parts of the page ask for them, and there can be thousands.
    if (this.listed?.variables !== moment.variables || this.listed.folds !== folds) {
      this.listed = { variables: moment.variables, folds, rows: rowsOf(moment.variables, folds) };
    }
    return this.listed.rows;
  }

  /** The line that the key for a question means. */
  chosen(): Row | null {
    const { moment, selected } = this.get();
    if (!moment) return null;
    const { access, tick } = moment.state;
    return choose(this.rows(), selected, tick === this.crash() && access ? access.start : null);
  }

  /** Asks about the bytes in the memory panel, or else about the chosen variable. */
  askChosen(): void {
    this.whenSettled(() => {
      const { memory, view } = this.get();
      const row = this.chosen();
      if (memory && view === "debug") this.askMemory();
      else if (row) this.askRow(row);
      else this.say("note.nothingToAsk");
    });
  }

  askMemory(): void {
    this.whenSettled(() => {
      const { memory } = this.get();
      if (!memory) return;
      const { start, length } = memory;
      const subject: Subject = { kind: "memory", start, length };
      void this.ask({ label: hex(start), subject, form: length === 4 ? "pointer" : "other" });
    });
  }

  askRow({ label }: Row): void {
    this.select(label);
    this.whenSettled(() => {
      // While the panels catch up the row can become another one.
      const row = this.chosen();
      if (row?.label === label && row.subject) void this.ask({ label, subject: row.subject, form: row.form });
      else this.say("note.noAnswer", { label });
    });
  }

  private async ask(asked: Asked): Promise<void> {
    const from = this.settled()?.state;
    if (!from) return;
    const { label, subject, form } = asked;
    const answer = await this.question({ kind: "ask", subject, direction: "back" }, asked);
    if (!answer) return;
    const { found, state, milliseconds } = answer;
    if (!state) {
      this.say("note.neverWritten", { label });
      return;
    }
    const place = answerPlace(found.place, state);
    const stop = stopAt(state, "answer", {
      label,
      asked: from.tick,
      frame: "frame" in subject ? frameId(from, subject.frame) : null,
      place,
      // Only the place of the value itself has the form of the value.
      format: place && !place.whole ? "bytes" : formatOf(form, place?.length ?? 0),
      written: state.access?.write ? state.access : null,
      replayed: found.replayed,
      skipped: found.skipped,
      milliseconds,
    });
    const trail = extend(this.get().trail, from, from.tick === this.crash(), stop);
    const memory = this.get().memory && place ? this.around(place.start, place.length === 1 ? 1 : 4) : null;
    this.move(state.tick, { trail, ...(memory && { memory }) });
  }

  async step(step: Step): Promise<void> {
    // A key that is held down must not fill a queue.
    if (this.running && !this.running.asks) return;
    this.stop();
    const { overview, position } = this.get();
    const back = step.endsWith("Back");
    const runs = step === "run" || step === "runBack";
    if (!runs && position === (back ? 0 : overview.end)) {
      this.say(back ? "note.start" : "note.end");
      return;
    }
    if (step === "outBack" && this.ended()) {
      this.say("note.ended");
      return;
    }
    // Without debug information there are only instructions.
    if (!overview.symbols && step.startsWith("into")) {
      this.moveBy(back ? -1 : 1);
      return;
    }
    const way = overview.symbols || !step.startsWith("line") ? step : back ? "instructionBack" : "instruction";
    const points = runs ? [...this.get().breakpoints] : [];
    const answer = await this.question({ kind: "step", step: way, breakpoints: points }, null);
    if (!answer) return;
    const { found } = answer;
    if (found.tick === null) {
      const key = step.startsWith("out") ? "note.noCall" : back ? "note.noLineBefore" : "note.noLineAfter";
      this.say(key);
      return;
    }
    this.move(found.tick);
    if (found.reached === "found") return;
    const start = found.reached === "start";
    const none = this.get().breakpoints.length === 0;
    const key = start
      ? none
        ? "note.startWithoutBreakpoints"
        : "note.startWithoutHit"
      : none
        ? "note.endWithoutBreakpoints"
        : "note.endWithoutHit";
    this.say(key);
  }

  /** A breakpoint on a line without code is dropped. It would keep every run from starting. */
  private async send(id: string, from: number, action: Action, signal: AbortSignal): Promise<JumpView> {
    try {
      return await this.reader.jump(id, from, action, signal);
    } catch (error) {
      const breakpoints = action.kind === "step" ? withoutRefused(action.breakpoints, error) : null;
      if (action.kind !== "step" || !breakpoints || signal.aborted) throw error;
      this.keepBreakpoints(withoutRefused(this.get().breakpoints, error) ?? this.get().breakpoints);
      return this.send(id, from, { ...action, breakpoints }, signal);
    }
  }

  /**
   * Sends a question and tells how far it is. It also loads the state of the
   * answer, so that the question can be cancelled until there is something to
   * show. Nothing if it was cancelled or failed.
   */
  private async question(
    action: Action,
    asked: Asked | null,
  ): Promise<{ found: JumpView; state: StateView | null; milliseconds: number } | null> {
    this.stop();
    const from = this.get().position;
    const started = performance.now();
    const abort = new AbortController();
    const id = crypto.randomUUID();
    this.running = { id, abort, asks: asked !== null };
    const query: Query = { from, action, asked, progress: { done: 0, total: 0, waiting: false } };
    this.set({ note: null });
    const timer = setTimeout(() => {
      this.set({ query });
      void this.follow(id, abort.signal);
    }, quick);
    try {
      const found = await this.send(id, from, action, abort.signal);
      const milliseconds = performance.now() - started;
      const state = asked && found.tick !== null ? await this.reader.state(found.tick, abort.signal) : null;
      return abort.signal.aborted ? null : { found, state, milliseconds };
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
        const news = progress.total > 0 || progress.waiting !== query?.progress.waiting;
        if (query && news && this.answering(id)) this.set({ query: { ...query, progress } });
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
    const { asked, action } = query;
    const run = () => {
      if (asked) void this.ask(asked);
      else if (action.kind === "step") void this.step(action.step);
    };
    this.say(total > 0 ? "note.cancelled" : "note.cancelledEarly", { done, total }, { text: "query.again", run });
  }

  /** Leaves the innermost thing that is open. */
  escape(): void {
    const { view, trail, memory, position } = this.get();
    if (this.running) this.cancel();
    else if (this.wish) this.wish = null;
    else if (view !== "debug") this.show("debug");
    else if (trail.stops.length > 0 && stopHere(trail, position) !== 0) this.goTo(0);
    else if (memory) this.set({ memory: null });
  }
}
