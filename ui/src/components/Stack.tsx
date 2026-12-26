import { omittedFrames } from "../debugger/frames.ts";
import { stopHere } from "../debugger/trail.ts";
import { hex } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { usable } from "./buttons.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { Icon } from "./icons.tsx";
import { functionName } from "./names.ts";

function Frames() {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const moment = useDebuggerState((state) => state.moment);
  const symbols = useDebuggerState((state) => state.overview.symbols);
  if (!moment) return null;
  const omitted = omittedFrames(moment.state);
  if (moment.state.frames.length === 0) {
    return <p className="px-5 text-[13px] leading-[19px] text-quiet">{t("stack.none")}</p>;
  }
  return (
    <>
      <ol className="font-mono">
        {moment.state.frames.map((frame, index) => (
          <li key={index}>
            <button
              type="button"
              className="group flex w-full justify-between gap-2 px-5 py-[3px] text-left text-small hover:bg-hover aria-[current]:bg-hover aria-[current]:font-bold"
              aria-current={index === moment.frame ? "true" : undefined}
              onClick={() => {
                debug.chooseFrame(index);
              }}
            >
              <span className="min-w-0 wrap-anywhere">{functionName(text, frame).replace(/\(\)$/, "")}</span>
              <span className="flex-none text-right font-normal text-quiet">
                {frame.line !== null
                  ? t("stack.line", { line: String(frame.line) })
                  : symbols
                    ? t("stack.noSource")
                    : hex(frame.offset, 4)}
                {frame.inlined && <span className="block text-note">{t("stack.inlined")}</span>}
              </span>
            </button>
          </li>
        ))}
      </ol>
      {omitted > 0 && (
        <p className="px-5 pt-1 text-small text-quiet">
          {t("stack.omitted", { count: omitted })}
        </p>
      )}
    </>
  );
}

function Jumps() {
  const { t } = useText();
  const debug = useDebugger();
  const trail = useDebuggerState((state) => state.trail);
  const { stops, at } = trail;
  const current = useDebuggerState((state) => stopHere(state.trail, state.position));
  return (
    <>
      <div className="flex min-h-[44px] items-center justify-between px-5 pt-3.5 pb-1">
        <h2>{t("jumps.title")}</h2>
        {stops.length > 0 && (
          <span className="flex gap-1">
            <button
              type="button"
              className="button button-icon"
              aria-label={t("jumps.back")}
              title={`${t("jumps.back")} (Alt+${t("key.left")})`}
              {...usable(current !== 0, () => {
                debug.jump(-1);
              })}
            >
              <Icon shape="back" />
            </button>
            <button
              type="button"
              className="button button-icon"
              aria-label={t("jumps.forward")}
              title={`${t("jumps.forward")} (Alt+${t("key.right")})`}
              {...usable(at < stops.length - 1, () => {
                debug.jump(1);
              })}
            >
              <Icon shape="forward" />
            </button>
          </span>
        )}
      </div>
      {stops.length === 0 && <p className="px-5 text-[13px] leading-[19px] text-quiet">{t("jumps.none")}</p>}
      <ol>
        {stops.map(({ why, answer, line, offset, tick }, index) => {
          const here = index === current;
          return (
            <li key={index} className="grid grid-cols-[22px_minmax(0,1fr)] gap-[9px] px-5 py-[5px]">
              <span
                className={`h-5 border text-center font-mono text-[12px] leading-[18px] font-bold ${here ? "border-now bg-now text-dark" : "border-edge"}`}
              >
                {index + 1}
              </span>
              <span>
                <button
                  type="button"
                  className="link text-small wrap-anywhere"
                  aria-current={here ? "step" : undefined}
                  onClick={() => {
                    debug.goTo(index);
                  }}
                >
                  {why === "answer" ? t("variables.ask", { label: answer?.label ?? "" }) : t(`jumps.${why}`)}
                </button>
                <span className="block font-mono text-[12px] leading-[15px] text-quiet">
                  {line === null
                    ? t("jumps.offset", { offset: hex(offset, 4), tick })
                    : t("jumps.line", { line: String(line), tick })}
                </span>
              </span>
            </li>
          );
        })}
      </ol>
    </>
  );
}

export function Stack() {
  const { t } = useText();
  return (
    <div className="pane pane-stack scroll py-2.5" tabIndex={0} role="region" aria-label={t("stack.title")}>
      <h2 className="px-5 pb-1">{t("stack.title")}</h2>
      <Frames />
      <Jumps />
    </div>
  );
}
