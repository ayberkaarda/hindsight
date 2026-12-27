import { useEffect, useRef, type RefObject } from "react";
import { valuesInLine } from "../debugger/code.ts";
import { rowsOf } from "../debugger/values.ts";
import { argument, fileName, readable } from "../format.ts";
import { useText, type Text } from "../i18n/index.ts";
import { Bytecode } from "./Bytecode.tsx";
import { useDebugger, useDebuggerState } from "./context.ts";
import { openEditor, type Editor } from "./editor.ts";
import { useInternals, useLag, type Source } from "./hooks.ts";
import { failure, functionName } from "./names.ts";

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

/** Why there is no source to show. */
function whyNoSource(text: Text, source: Source, ended: boolean): { title: string; body: string } {
  const { t } = text;
  if (ended) return { title: t("source.ended"), body: t("source.endedBody") };
  switch (source.kind) {
    case "missing":
      return { title: t("source.missing"), body: t("source.missingBody", { file: readable(source.path) }) };
    case "failed":
      return { title: t("source.failed"), body: failure(text, source.error) };
    default:
      return { title: t("source.noLine"), body: t("source.noLineBody") };
  }
}

/** Stands in for the source: why there is none, and the bytecode. */
function NoSource({ source }: { source: Source }) {
  const text = useText();
  const { t } = text;
  const moment = useDebuggerState((state) => state.moment);
  const { symbols, path } = useDebuggerState((state) => state.overview);
  const { shown, late, error } = useInternals(moment);
  const behind = useLag(late);
  if (!moment) return null;
  const ended = moment.state.frames.length === 0;
  const { title, body } = whyNoSource(text, source, ended);
  const frame = shown?.moment.state.frames[shown.moment.frame];
  return (
    <div className="flex h-full flex-col">
      {(symbols || ended) && (
        <div className="flex-none px-5 pt-2.5 pb-3">
          <h2>{title}</h2>
          <p className="mt-0.5 max-w-[680px] text-small wrap-anywhere">{body}</p>
          {source.kind === "missing" && (
            <pre className="command mt-2 max-w-[680px] py-2! font-mono" tabIndex={0}>
              hindsight serve {argument(path ?? "program.hsr")} --source FOLDER
            </pre>
          )}
        </div>
      )}
      {error && <p className="px-5 pt-2.5 text-small">{failure(text, error)}</p>}
      {shown && !ended && (
        <div className={`flex min-h-0 flex-1 flex-col ${behind ? "stale" : ""}`}>
          <Bytecode shown={shown} title={t("code.title", { function: frame ? functionName(text, frame) : "" })} />
        </div>
      )}
    </div>
  );
}

export function CodePane({ source, caret }: { source: Source; caret: Caret }) {
  const { t } = useText();
  const changed = useDebuggerState((state) => state.changed);
  const ended = useDebuggerState((state) => state.moment?.state.frames.length === 0);
  const several = useDebuggerState((state) => state.overview.files.filter(({ available }) => available).length > 1);
  return (
    <div className={`pane pane-main flex flex-col ${ended ? "narrow:h-auto" : ""}`}>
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
      {source.kind !== "text" && source.kind !== "waiting" && <NoSource source={source} />}
    </div>
  );
}
