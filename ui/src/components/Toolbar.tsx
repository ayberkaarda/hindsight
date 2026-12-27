import { useState, type ReactNode, type RefObject } from "react";
import { fileName, parseTick } from "../format.ts";
import { useText, type MessageKey } from "../i18n/index.ts";
import { usable } from "./buttons.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { Icon } from "./icons.tsx";

/** The key of a button. It is not a part of its name, and a narrow window has no room for it. */
export const KeyHint = ({ children }: { children: string }) => (
  <kbd className="tight:hidden" aria-hidden="true">
    {children}
  </kbd>
);

function GoTo({ field }: { field: RefObject<HTMLInputElement | null> }) {
  const { t, number } = useText();
  const debug = useDebugger();
  const end = useDebuggerState((state) => state.overview.end);
  const position = useDebuggerState((state) => state.position);
  const [typed, setTyped] = useState<string | null>(null);
  const [wrong, setWrong] = useState(false);
  const reset = () => {
    setTyped(null);
    setWrong(false);
  };
  return (
    <label className="relative flex items-center gap-2 text-small">
      <span>
        {t("tool.goto")} <span className="text-quiet">
          <KeyHint>G</KeyHint>
        </span>
      </span>
      <input
        ref={field}
        className="field w-[126px] text-right font-mono"
        inputMode="numeric"
        autoComplete="off"
        value={typed ?? number(position)}
        aria-invalid={wrong}
        aria-describedby={wrong ? "tick-error" : undefined}
        onChange={(event) => {
          setTyped(event.target.value);
          setWrong(false);
        }}
        onBlur={reset}
        onKeyDown={(event) => {
          if (event.key === "Escape" && typed !== null) {
            event.preventDefault();
            reset();
          }
          if (event.key !== "Enter") return;
          event.preventDefault();
          const tick = parseTick(typed ?? String(position), end);
          if (tick === null) setWrong(true);
          else {
            debug.move(tick);
            reset();
          }
        }}
      />
      {wrong && (
        <span
          id="tick-error"
          role="alert"
          className="absolute top-[34px] right-0 z-9 border border-bad bg-bad-ground px-[9px] py-[5px] leading-[18px] whitespace-nowrap"
        >
          {t("tool.gotoError", { end })}
        </span>
      )}
    </label>
  );
}

interface Tool {
  text: MessageKey;
  title?: MessageKey;
  keys: string;
  run: () => void;
  className?: string;
  children?: ReactNode;
  after?: ReactNode;
}

export function Toolbar({ goto }: { goto: RefObject<HTMLInputElement | null> }) {
  const { t } = useText();
  const debug = useDebugger();
  const { name, symbols, end } = useDebuggerState((state) => state.overview);
  const atStart = useDebuggerState((state) => state.position === 0);
  const ended = useDebuggerState(() => debug.ended());
  const atEnd = useDebuggerState((state) => state.position === end);
  const internals = useDebuggerState((state) => state.view === "internals");
  const memory = useDebuggerState((state) => state.memory !== null && state.view === "debug");

  const tool = (off: boolean, { text, title = text, keys, run, className = "", children, after }: Tool) => (
    <button type="button" className={`button ${className}`} title={`${t(title)} (${keys})`} {...usable(!off, run)}>
      {children}
      <span>{t(text)}</span>
      {after}
      {keys.length <= 4 && <KeyHint>{keys}</KeyHint>}
    </button>
  );
  const tick = (off: boolean, label: MessageKey, shown: string, keys: string, by: number) => (
    <button
      type="button"
      className="button"
      title={`${t(label)} (${keys})`}
      {...usable(!off, () => {
        debug.moveBy(by);
      })}
    >
      <span>{shown}</span>
      <span className="sr-only">{t(label)}</span>
      <KeyHint>{keys}</KeyHint>
    </button>
  );
  const step = (kind: Parameters<typeof debug.step>[0]) => () => {
    void debug.step(kind);
  };

  return (
    <header className="flex min-h-[46px] flex-none flex-wrap items-center gap-x-3.5 gap-y-1.5 bg-raised px-(--side) py-[7px]">
      <div className="flex min-w-0 items-center gap-3">
        <span className="text-[16px] leading-[22px] font-bold">{t("app.name")}</span>
        <button
          type="button"
          className="link min-w-0 text-left font-mono text-small font-normal wrap-anywhere"
          title={t("tool.about")}
          onClick={() => {
            debug.show("about");
          }}
        >
          {fileName(name)}
        </button>
      </div>
      <div role="toolbar" aria-label={t("tool.time")} className="ml-auto flex flex-wrap gap-x-3 gap-y-1.5 narrow:ml-0">
        <div className="flex gap-1">
          {tool(atStart, { text: "tool.runBack", keys: "⇧F5", run: step("runBack"), children: <Icon shape="runBack" /> })}
          {tool(atStart || ended, {
            text: "tool.outBack",
            title: "tool.outBackTitle",
            keys: "Ctrl+⇧F11",
            run: step("outBack"),
            className: "tight:hidden",
            children: <Icon shape="outBack" />,
          })}
          {tool(atStart, {
            text: symbols ? "tool.lineBack" : "tool.instructionBack",
            keys: "⇧F10",
            run: step("lineBack"),
            children: <Icon shape="back" />,
          })}
          {tick(atStart, "tool.tickBack", "−1", ",", -1)}
        </div>
        <div className="flex gap-1">
          {tick(atEnd, "tool.tick", "+1", ".", 1)}
          {tool(atEnd, {
            text: symbols ? "tool.line" : "tool.instruction",
            keys: "F10",
            run: step("line"),
            after: <Icon shape="forward" />,
          })}
          {tool(atEnd, { text: "tool.run", keys: "F5", run: step("run"), after: <Icon shape="run" /> })}
        </div>
      </div>
      <GoTo field={goto} />
      <div className="flex gap-1">
        <button
          type="button"
          className="button"
          aria-pressed={memory}
          onClick={() => {
            debug.toggleMemory();
          }}
        >
          <span>{t("tool.memory")}</span>
          <KeyHint>M</KeyHint>
        </button>
        <button
          type="button"
          className="button"
          aria-pressed={internals}
          onClick={() => {
            debug.toggleInternals();
          }}
        >
          <span>{t("tool.internals")}</span>
          <KeyHint>I</KeyHint>
        </button>
        <button
          type="button"
          className="button"
          title={`${t("tool.keys")} (?)`}
          onClick={() => {
            debug.showKeys(true);
          }}
        >
          <kbd aria-hidden="true">?</kbd>
          <span className="sr-only">{t("tool.keys")}</span>
        </button>
      </div>
    </header>
  );
}
