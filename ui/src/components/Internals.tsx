import type { SlotView } from "../bindings/SlotView.ts";
import { hex, readable } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { Bytecode, MachineCode } from "./Bytecode.tsx";
import { useDebuggerState } from "./context.ts";
import { useInternals, useLag, type Source } from "./hooks.ts";
import { failure, functionName } from "./names.ts";
import { Segments } from "./Segments.tsx";

const registers = ["rbx", "rbp", "r11", "r12", "r13", "r14", "r15"] as const;

/** Whole numbers of 32 bits look like the addresses that they often are. */
function slotText({ text }: SlotView): string {
  if (!/^(-?\d+|0x[0-9a-f]+)$/.test(text)) return text;
  const value = BigInt.asUintN(64, BigInt(text));
  const small = value < 2n ** 32n || value >= 2n ** 64n - 2n ** 31n;
  return small ? hex(Number(BigInt.asUintN(32, value))) : `0x${value.toString(16)}`;
}

/** The machine below the program: snapshots, bytecode, machine code and slots. */
export function Internals({ source, stale }: { source: Source; stale: boolean }) {
  const text = useText();
  const { t, number } = text;
  const latest = useDebuggerState((state) => state.moment);
  const crash = useDebuggerState(({ overview }) => (overview.outcome?.kind === "trapped" ? overview.end : null));
  const { shown, late, error } = useInternals(latest);
  const behind = useLag(late);
  // The line and the code below it have to belong to the same tick.
  const moment = shown?.moment ?? null;
  const frame = moment?.state.frames[moment.frame];
  const ended = latest?.state.frames.length === 0;
  const line = frame?.line ?? null;
  const code = source.kind === "text" && source.number === frame?.file && line !== null ? source.view.text.split("\n", line)[line - 1]?.trim() : null;
  const same = shown?.view.code.filter((entry) => entry.line === line && entry.file === frame?.file) ?? [];
  const machine = same.reduce((sum, entry) => sum + entry.machine.length, 0);
  return (
    <>
      <Segments />
      {!ended && line !== null && (
        <p className={`flex flex-none flex-wrap items-baseline gap-x-4 px-(--side) py-1.5 font-mono text-small ${moment?.state.tick === crash ? "bg-bad-ground" : "bg-now-ground"}`}>
          {t("stack.line", { line: String(line) })}
          <b className="wrap-anywhere">{code && readable(code)}</b>
          {same.length > 0 && (
            <span className="ml-auto font-sans">
              {t("title.bytecode", { count: same.length })}
              {machine > 0 && `, ${t("title.machine", { count: machine })}`}
            </span>
          )}
        </p>
      )}
      <div className={`panes ${stale || behind ? "stale" : ""}`}>
        {(ended || error) && <p className="flex-1 px-5 py-2.5 text-small">{error ? failure(text, error) : t("code.none")}</p>}
        {behind && moment && !ended && (
          <p role="status" className="note-stale">
            {t("stale.tick", { tick: number(moment.state.tick) })}
          </p>
        )}
        {shown && frame && !ended && (
          <>
            <div className="pane flex h-full flex-[1_1_482px] narrow:h-[420px] narrow:flex-[1_1_100%]">
              <Bytecode shown={shown} title={t("code.title", { function: functionName(text, frame) })} />
            </div>
            <div className="pane flex h-full flex-[1_1_560px] narrow:h-[420px] narrow:flex-[1_1_100%]">
              <MachineCode shown={shown} />
            </div>
            <div className="pane scroll flex-[0_1_262px] py-2.5 narrow:flex-[1_1_100%]" tabIndex={0} role="region" aria-label={t("code.slots")}>
              <h2 className="px-5 pb-1">{t("code.slots")}</h2>
              <ol className="font-mono">
                {shown.view.slots.map((slot, index) => (
                  <li key={index} className="grid grid-cols-[30px_76px_minmax(0,1fr)] gap-1 px-5 text-[12px] leading-[21px]">
                    <span>s{index}</span>
                    <span className="font-sans text-quiet">{t(`code.${slot.kind}`)}</span>
                    <span className="text-right wrap-anywhere">{slotText(slot)}</span>
                  </li>
                ))}
              </ol>
              {shown.view.compiled && (
                <>
                  <h2 className="px-5 pt-3 pb-1">{t("code.registers")}</h2>
                  <dl>
                    {registers.map((register) => (
                      <div key={register} className="grid grid-cols-[30px_minmax(0,1fr)] gap-1 px-5 text-[12px] leading-5">
                        <dt className="font-mono">{register}</dt>
                        <dd className="text-quiet">{t(`code.${register}`)}</dd>
                      </div>
                    ))}
                  </dl>
                </>
              )}
            </div>
          </>
        )}
      </div>
    </>
  );
}
