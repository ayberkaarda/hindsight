import { useEffect, useRef, type ReactNode } from "react";
import { commandOf, type Command, type Focus } from "../debugger/keys.ts";
import { fileName } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { About } from "./About.tsx";
import { Answer } from "./Answer.tsx";
import { useLeaving } from "./buttons.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { Footer } from "./Footer.tsx";
import { useLag, useSource } from "./hooks.ts";
import { Internals } from "./Internals.tsx";
import { Keys } from "./Keys.tsx";
import { Lanes } from "./Lanes.tsx";
import { MemoryPanel } from "./MemoryPanel.tsx";
import { CodePane } from "./CodePane.tsx";
import { Stack } from "./Stack.tsx";
import { Timeline } from "./Timeline.tsx";
import { TitleBar } from "./TitleBar.tsx";
import { Toolbar } from "./Toolbar.tsx";
import { Variables } from "./Variables.tsx";

function focusOf(target: EventTarget | null): Focus {
  if (!(target instanceof HTMLElement)) return "other";
  if (target.dataset["source"] !== undefined) return "source";
  if (target instanceof HTMLInputElement) return /^(range|radio)$/.test(target.type) ? "other" : "field";
  return target instanceof HTMLSelectElement ? "field" : "other";
}

/**
 * One listener for the whole page, so that a key works wherever the focus is.
 * `run` tells whether it uses the key. If not, it stays with the browser.
 */
function useKeys(run: (command: Command, focus: Focus) => boolean): void {
  const latest = useRef(run);
  useEffect(() => {
    latest.current = run;
  });
  useEffect(() => {
    const press = (event: KeyboardEvent) => {
      // An open list of keys is a dialog and closes by itself.
      if (event.defaultPrevented || document.querySelector("dialog[open]")) return;
      const focus = focusOf(event.target);
      const command = commandOf(event, focus);
      if (command && latest.current(command, focus)) event.preventDefault();
    };
    document.addEventListener("keydown", press);
    return () => {
      document.removeEventListener("keydown", press);
    };
  }, []);
}

/** Tells what is wrong with the file, or what the program lacks. */
export function FileBanner() {
  const { t, number } = useText();
  const { damage, symbols, segments } = useDebuggerState((state) => state.overview);
  return (
    <>
      {damage && (
        <div className="banner bg-bad-ground">
          <b>{t("damage.title")}</b>
          <span className="flex-[1_1_400px]">
            {t("damage.body", { offset: number(damage.offset), count: segments.length })}
          </span>
        </div>
      )}
      {!symbols && (
        <div className="banner bg-hover">
          <b>{t("symbols.title")}</b>
          <span className="flex-[1_1_400px]">{t("symbols.body")}</span>
        </div>
      )}
    </>
  );
}

function DebugView({ children }: { children: ReactNode }) {
  const leaving = useLeaving<HTMLDivElement>();
  return (
    <div ref={leaving} className="flex h-dvh min-h-[640px] flex-col narrow:h-auto narrow:min-h-dvh">
      {children}
    </div>
  );
}

export function Screen() {
  const { t, number } = useText();
  const debug = useDebugger();
  const view = useDebuggerState((state) => state.view);
  const memory = useDebuggerState((state) => state.memory);
  const keys = useDebuggerState((state) => state.keys);
  const moment = useDebuggerState((state) => state.moment);
  const stale = useLag(useDebuggerState((state) => state.moment?.state.tick !== state.position));
  const goto = useRef<HTMLInputElement>(null);
  const caret = useRef<(() => number) | null>(null);
  const frame = moment?.state.frames[moment.frame];
  const source = useSource(frame?.file ?? null);

  useKeys((command, focus) => {
    if (view === "about" && command !== "escape" && command !== "keys") return false;
    const { overview } = debug.get();
    switch (command) {
      case "tickBack":
        debug.moveBy(-1);
        break;
      case "tick":
        debug.moveBy(1);
        break;
      case "start":
        debug.move(0);
        break;
      case "end":
        debug.move(overview.end);
        break;
      case "jumpBack":
        debug.jump(-1);
        break;
      case "jumpForward":
        debug.jump(1);
        break;
      case "goto":
        goto.current?.focus();
        goto.current?.select();
        break;
      case "ask":
        debug.askChosen();
        break;
      case "memory":
        debug.toggleMemory();
        break;
      case "internals":
        debug.toggleInternals();
        break;
      case "keys":
        debug.showKeys(true);
        break;
      case "escape":
        debug.escape();
        break;
      case "breakpoint": {
        const line = focus === "source" ? caret.current?.() : frame?.line;
        if (line && source.kind === "text") debug.breakpoint(source.view.path, line, source.view.code);
        break;
      }
      default:
        void debug.step(command);
    }
    return true;
  });

  useEffect(() => {
    document.title = `${fileName(debug.get().overview.name)} – ${t("app.name")}`;
  }, [debug, t]);

  return (
    <>
      {view === "about" ? (
        <About />
      ) : (
        <DebugView>
          <Toolbar goto={goto} />
          <main className="flex min-h-0 flex-1 flex-col">
            <FileBanner />
            <TitleBar />
            <Timeline />
            {view === "internals" ? (
              <Internals source={source} stale={stale} />
            ) : (
              <>
                <Lanes stale={stale} />
                <div className={`panes ${stale ? "stale" : ""}`}>
                  <Stack />
                  <CodePane source={source} caret={caret} />
                  <div className="pane pane-values scroll pt-2.5 pb-1.5" tabIndex={0} role="region" aria-label={t("lanes.value")}>
                    <Answer />
                    <Variables />
                  </div>
                  {stale && moment && (
                    <p role="status" className="note-stale">
                      {t("stale.tick", { tick: number(moment.state.tick) })}
                    </p>
                  )}
                </div>
                {memory && <MemoryPanel range={memory} />}
              </>
            )}
          </main>
          <Footer />
        </DebugView>
      )}
      {keys && <Keys />}
    </>
  );
}
