import type { Overview } from "../bindings/Overview.ts";
import type { ProfileView } from "../bindings/ProfileView.ts";
import type { Moment, Note, Query } from "../debugger/debugger.ts";
import { segmentAt } from "../debugger/ticks.ts";
import { stopHere, type Stop, type Trail } from "../debugger/trail.ts";
import { fileName, hex } from "../format.ts";
import { useText, type Text } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useLag } from "./hooks.ts";
import { useLeaving } from "./buttons.ts";
import { functionName, message, placeName, reason } from "./names.ts";
import { KeyHint } from "./Toolbar.tsx";

/** The answer that belongs to a tick. */
export function answerAt({ stops, at }: Trail, tick: number): (Stop & { answer: NonNullable<Stop["answer"]> }) | null {
  const stop = stops[at];
  return stop?.answer && stop.tick === tick ? { ...stop, answer: stop.answer } : null;
}

function searching({ t }: Text, { asked, action }: Query): string {
  if (asked) return t("title.asking", { label: asked.label });
  const step = action.kind === "step" ? action.step : "run";
  if (step === "run" || step === "runBack") return t(`title.${step}`);
  return t(step.endsWith("Back") ? "title.stepBack" : "title.step");
}

/** What is happening at the tick that the panels show. */
function headline(
  text: Text,
  { state }: Moment,
  overview: Overview,
  profile: ProfileView | null,
  trail: Trail,
): string {
  const { t } = text;
  const frame = state.frames[0];
  const place = placeName(text, frame);
  const { outcome } = overview;
  if (!frame && outcome) return outcome.kind === "exited" ? t("about.exited", { code: String(outcome.code) }) : t(`about.${outcome.kind === "stopped" ? "stopped" : "returned"}`);
  if (state.tick === overview.end && outcome) {
    const why = reason(text, overview, state);
    if (outcome.kind === "stopped") return t("title.stopped", { place });
    return t(outcome.kind === "trapped" ? "title.trap" : "title.end", { place, reason: why });
  }
  const found = answerAt(trail, state.tick);
  if (found && frame) {
    const values = {
      function: functionName(text, frame),
      label: found.answer.label,
      ticks: found.answer.asked - state.tick,
    };
    return frame.line === null
      ? t("title.wroteOffset", { ...values, offset: hex(frame.offset, 4) })
      : t("title.wroteLine", { ...values, line: String(frame.line) });
  }
  if (state.tick === 0) return t("title.start");
  if (frame?.instruction.startsWith("call import")) return t("title.host", { place });
  const file = profile?.opened.findLast(({ tick }) => tick < state.tick);
  return file ? t("title.file", { place, file: fileName(file.path) }) : place;
}

function QueryBanner({ query: { progress } }: { query: Query }) {
  const { t } = useText();
  const { total, waiting } = progress;
  const debug = useDebugger();
  const leaving = useLeaving<HTMLDivElement>();
  return (
    <div ref={leaving} className="banner bg-now-ground">
      <p className="flex-[1_1_300px]" role="status">
        <b>{t("query.title")}</b> {" "}
        {waiting ? t("query.waiting") : total > 0 ? t("query.progress", { done: progress.done, total }) : t("query.start")}
      </p>
      <button
        type="button"
        className="button"
        onClick={() => {
          debug.cancel();
        }}
      >
        <span>{t("query.cancel")}</span>
        <KeyHint>Esc</KeyHint>
      </button>
    </div>
  );
}

function OpenNote({ note: { key, values, again } }: { note: Note }) {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const leaving = useLeaving<HTMLDivElement>();
  return (
    <div ref={leaving} className="banner bg-hover">
      <p className="flex-[1_1_300px]" role="status">
        {message(text, key, values)}
      </p>
      {again && (
        <button type="button" className="button" onClick={again.run}>
          {t(again.text)}
        </button>
      )}
      <button
        type="button"
        className="button"
        onClick={() => {
          debug.closeNote();
        }}
      >
        {t("tool.close")}
      </button>
    </div>
  );
}

export function NoteBanner() {
  const note = useDebuggerState((state) => state.note);
  return note && <OpenNote note={note} />;
}

function BackToStart({ crash }: { crash: boolean }) {
  const { t } = useText();
  const debug = useDebugger();
  const leaving = useLeaving<HTMLButtonElement>();
  return (
    <button
      ref={leaving}
      type="button"
      className="button button-main"
      onClick={() => {
        debug.goTo(0);
      }}
    >
      {t(crash ? "title.backToCrash" : "title.backToQuestion")}
      <KeyHint>Esc</KeyHint>
    </button>
  );
}

export function TitleBar() {
  const text = useText();
  const { t, number } = text;
  const overview = useDebuggerState((state) => state.overview);
  const profile = useDebuggerState((state) => state.profile);
  const position = useDebuggerState((state) => state.position);
  const moment = useDebuggerState((state) => state.moment);
  const trail = useDebuggerState((state) => state.trail);
  const query = useDebuggerState((state) => state.query);
  const settled = moment?.state.tick === position;
  const moving = useLag(!settled);
  const title = query
    ? searching(text, query)
    : !moment || moving
      ? t("title.moving", { tick: position })
      : headline(text, moment, overview, profile, trail);
  return (
    <div className="flex-none">
      <div className="flex min-h-[42px] flex-wrap items-center gap-x-4 gap-y-1 px-(--side) py-1.5">
        <h1 tabIndex={-1} className="min-w-0 flex-[1_1_300px] text-title font-bold wrap-anywhere">{title}</h1>
        {trail.stops.length > 0 && stopHere(trail, position) !== 0 && !query && (
          <BackToStart crash={trail.stops[0]?.why === "crash"} />
        )}
        <p className="font-mono text-small text-quiet">
          {t("tool.goto")} <b className="text-ink">{number(position)}</b> {t("title.of", { end: overview.end })}{" "}
          <span className="ml-3 narrow:hidden">
            {t("title.segment", {
              segment: segmentAt(overview.segments, position),
              depth: moment && !moving ? moment.state.depth : "…",
            })}
          </span>
        </p>
      </div>
      <p className="sr-only" role="status">
        {moving ? "" : title}
      </p>
      {query ? <QueryBanner query={query} /> : <NoteBanner />}
    </div>
  );
}
