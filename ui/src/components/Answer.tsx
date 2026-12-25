import { readChange, type Change } from "../debugger/answer.ts";
import { hex, hexByte, isPrintable } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { useDebuggerState } from "./context.ts";
import { useAnswer } from "./hooks.ts";
import { failure } from "./names.ts";
import { answerAt } from "./TitleBar.tsx";

function Pieces({ pieces, after }: { pieces: Change["before"]; after: boolean }) {
  const { t } = useText();
  if (pieces.every(({ text }) => text === "")) return <span className="text-quiet">{t("answer.none")}</span>;
  return pieces.map(({ text, changed }, index) => (
    <span
      key={index}
      className={!changed ? "" : after ? "bg-now text-dark" : "underline decoration-bone decoration-2 underline-offset-4"}
    >
      {text}
    </span>
  ));
}

/** What a write changed. It is shown as long as the user is at that write. */
export function Answer() {
  const text = useText();
  const { t, number } = text;
  const moment = useDebuggerState((state) => state.moment);
  const trail = useDebuggerState((state) => state.trail);
  const overview = useDebuggerState((state) => state.overview);
  const stop = moment && answerAt(trail, moment.state.tick);
  const key = stop && JSON.stringify([stop.tick, stop.answer]);
  const read = useAnswer(key, async (reader, signal) =>
    stop ? readChange(reader, overview, moment.state, stop.answer, signal) : null,
  );
  if (!stop) return null;
  const { replayed, skipped, milliseconds, written } = stop.answer;
  const answer = read?.key === key ? read : null;
  const change = answer?.value;
  const count = replayed.length + skipped;
  return (
    <section className="px-5 pb-3">
      <h2>{t("answer.title")}</h2>
      {change && (
        <>
          <p className="font-mono text-value wrap-anywhere">
            <Pieces pieces={change.before} after={false} />
          </p>
          <p className="mt-1 font-mono text-value font-bold wrap-anywhere">
            <Pieces pieces={change.after} after />
          </p>
        </>
      )}
      {answer && !change && (
        <p className="text-small text-quiet">{answer.error ? failure(text, answer.error) : t("answer.unknown")}</p>
      )}
      {change?.strip && (
        <>
          <p className="mt-2.5 text-[12px] leading-[15px] text-quiet">
            {t("answer.strip", { from: hex(change.strip.start), to: hex(change.strip.start + 11) })}
          </p>
          <ul className="mt-[3px] grid grid-cols-12 border border-edge font-mono text-[12px]">
            {change.strip.bytes.map((byte, index) => {
              const address = (change.strip?.start ?? 0) + index;
              const hit = written && address >= written.start && address < written.start + written.length;
              return (
                <li key={index} className={`py-0.5 text-center leading-[15px] ${hit ? "bg-now font-bold text-dark" : ""}`}>
                  {hexByte(byte)}
                  <span className={`block ${hit ? "" : "text-quiet"}`} aria-hidden="true">
                    {isPrintable(byte) ? String.fromCharCode(byte) : "·"}
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}
      <p className="mt-2 text-[12px] leading-[15px] text-quiet">
        {t("answer.fact", {
          count,
          skipped,
          replayed: replayed.length,
          seconds: number(milliseconds / 1000, { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
        })}
      </p>
    </section>
  );
}
