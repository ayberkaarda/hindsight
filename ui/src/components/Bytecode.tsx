import type { CodeView } from "../bindings/CodeView.ts";
import { distanceOf, machineParts } from "../debugger/code.ts";
import { hex, readable } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import type { Shown } from "./hooks.ts";
import { Listing } from "./Listing.tsx";
import { functionName } from "./names.ts";

/** Marks everything that belongs to the line of the current instruction. */
function useBand({ view, moment }: Shown): (code: CodeView) => string {
  const debug = useDebugger();
  const current = view.code.find(({ position }) => position === view.current);
  const band = moment.state.tick === debug.crash() && moment.frame === 0 ? "same-line-bad" : "same-line";
  return (code) => {
    const now = code.position === view.current;
    const same = current?.line !== null && code.line === current?.line && code.file === current.file;
    return now ? `${band} font-bold` : same ? band : "";
  };
}

export function Bytecode({ shown, title }: { shown: Shown; title: string }) {
  const { t, number } = useText();
  const symbols = useDebuggerState((state) => state.overview.symbols);
  const { view, distances } = shown;
  const band = useBand(shown);
  return (
    <Listing
      title={title}
      count={view.code.length}
      current={view.code.findIndex(({ position }) => position === view.current)}
      row={(index) => {
        const code = view.code[index];
        if (!code) return null;
        const distance = distanceOf(distances, code);
        return (
          <div className={`instruction grid-cols-[50px_38px_minmax(230px,1fr)_40px] slim:grid-cols-[42px_30px_minmax(170px,1fr)_36px] ${band(code)}`}>
            <span className="text-quiet">{symbols ? (code.line ?? "") : hex(code.offset, 4)}</span>
            <span className="text-quiet">{code.position}</span>
            <span>{readable(code.text)}</span>
            <span className="text-right">
              {distance === 0
                ? t("lanes.now")
                : distance !== null && `${distance < 0 ? "−" : "+"}${number(Math.abs(distance))}`}
            </span>
          </div>
        );
      }}
    />
  );
}

export function MachineCode({ shown }: { shown: Shown }) {
  const text = useText();
  const { t } = text;
  const { view, moment } = shown;
  const band = useBand(shown);
  const frame = moment.state.frames[moment.frame];
  const title = t("code.machine", { function: frame ? functionName(text, frame) : "" });
  const lines = view.code.flatMap((code) => code.machine.map((machine) => ({ code, ...machineParts(machine) })));
  if (lines.length === 0) {
    return (
      <section className="px-5 pt-2.5">
        <h2 className="pb-1.5">{title}</h2>
        <p className="text-small text-quiet">{t("code.noMachine")}</p>
      </section>
    );
  }
  return (
    <Listing
      title={title}
      count={lines.length}
      current={lines.findIndex(({ code }) => code.position === view.current)}
      row={(index) => {
        const line = lines[index];
        if (!line) return null;
        const first = lines[index - 1]?.code !== line.code;
        return (
          <div className={`instruction grid-cols-[38px_38px_minmax(230px,1fr)] ${band(line.code)}`}>
            <span className="text-quiet">{line.at}</span>
            {/* The bytecode instruction that this code belongs to */}
            <span className="text-quiet">{first && line.code.position}</span>
            <span>{line.instruction}</span>
          </div>
        );
      }}
    />
  );
}
