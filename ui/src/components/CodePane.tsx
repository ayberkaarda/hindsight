import { useEffect, useRef, type RefObject } from "react";
import { valuesInLine } from "../debugger/code.ts";
import { rowsOf } from "../debugger/values.ts";
import { fileName } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { Bytecode } from "./Bytecode.tsx";
import { useDebugger, useDebuggerState } from "./context.ts";
import { openEditor, type Editor } from "./editor.ts";
import { useInternals, type Source } from "./hooks.ts";
import { functionName } from "./names.ts";

/** Answers which line the text cursor is in. */
type Caret = RefObject<(() => number) | null>;

function SourceText({ source, caret }: { source: Extract<Source, { kind: "text" }>["view"]; caret: Caret }) {
  const { t } = useText();
  const debug = useDebugger();
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<Editor>(null);
  const moment = useDebuggerState((state) => state.moment);
  const breakpoints = useDebuggerState((state) => state.breakpoints);
  const label = t("source.label", { file: fileName(source.path) });

  useEffect(() => {
    if (!host.current) return;
    const opened = openEditor(host.current, source, label, (line) => {
      debug.breakpoint(source.path, line, source.code);
    });
    editor.current = opened;
    caret.current = opened.caret;
    return () => {
      caret.current = null;
      opened.destroy();
    };
  }, [source, label, debug, caret]);

  useEffect(() => {
    if (!moment) return;
    const line = moment.state.frames[moment.frame]?.line ?? null;
    const trapped = moment.state.tick === debug.crash() && moment.frame === 0;
    const text = line === null ? "" : (source.text.split("\n", line)[line - 1] ?? "");
    // At a trap only the address that caused it matters.
    const rows = rowsOf(moment.variables).filter(({ outside }) => outside || !trapped);
    const values = valuesInLine(text, rows).map(({ label, head }) => `${label} = ${head}`);
    editor.current?.mark({
      line,
      kind: trapped ? "trap" : moment.frame === 0 ? "now" : "outer",
      values: [...(trapped ? [t("source.trap")] : []), ...values].join(", "),
      breakpoints: breakpoints.filter(({ file }) => file === source.path).map(({ line }) => line),
    });
  }, [moment, breakpoints, source, label, debug, t]);

  return <div ref={host} data-source="" className="min-h-0 flex-1" />;
}

/** Stands in for the source: why there is none, and the bytecode. */
function NoSource({ source }: { source: Source }) {
  const text = useText();
  const { t } = text;
  const moment = useDebuggerState((state) => state.moment);
  const symbols = useDebuggerState((state) => state.overview.symbols);
  const shown = useInternals(moment);
  const frame = moment?.state.frames[moment.frame];
  const missing = source.kind === "missing";
  return (
    <div className="flex h-full flex-col">
      {symbols && (
        <div className="flex-none px-5 pt-2.5 pb-3">
          <h2>{t(missing ? "source.missing" : "source.noLine")}</h2>
          <p className="mt-0.5 max-w-[680px] text-small wrap-anywhere">
            {missing ? t("source.missingBody", { file: source.path }) : t("source.noLineBody")}
          </p>
          {missing && (
            <pre className="command mt-2 max-w-[680px] py-2! font-mono" tabIndex={0}>
              hindsight serve wordcount.hsr --source FOLDER
            </pre>
          )}
        </div>
      )}
      {shown && <Bytecode shown={shown} title={t("code.title", { function: frame ? functionName(text, frame) : "" })} />}
    </div>
  );
}

export function CodePane({ source, caret }: { source: Source; caret: Caret }) {
  const { t } = useText();
  const changed = useDebuggerState((state) => state.changed);
  const several = useDebuggerState((state) => state.overview.files.filter(({ available }) => available).length > 1);
  return (
    <div className="pane pane-main flex flex-col">
      {source.kind === "text" && (
        <>
          {several && (
            <p className="flex-none border-b border-rule px-5 py-[5px] font-mono text-[12px] leading-4 text-quiet">
              {fileName(source.view.path)}
            </p>
          )}
          <SourceText source={source.view} caret={caret} />
        </>
      )}
      <p className="sr-only" role="status">
        {changed && t(changed.on ? "source.breakpointOn" : "source.breakpointOff", { line: String(changed.line) })}
      </p>
      {(source.kind === "missing" || source.kind === "none") && <NoSource source={source} />}
    </div>
  );
}
