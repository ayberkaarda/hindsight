import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef } from "react";
import type { Row } from "../debugger/values.ts";
import { useText, type Text } from "../i18n/index.ts";
import { usable, useLeaving } from "./buttons.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { AskIcon, Icon } from "./icons.tsx";
import { functionName } from "./names.ts";
import { KeyHint } from "./Toolbar.tsx";

/** The second line: where a pointer leads, or the type, and why a question is not possible. */
function noteOf({ t }: Text, row: Row): string {
  if (row.missing) return row.ty ?? "";
  if (row.hidden) return t("doubt.hidden", { label: row.label });
  if (row.doubt === "reused" || row.doubt === "constant") return t(`doubt.${row.doubt}`);
  const reasons: string[] = [];
  if (row.outside) reasons.push(row.text ? t("variables.outsideText", { text: row.text }) : t("variables.outside"));
  else if (row.head === "0x00000000" && row.target === null) reasons.push(t("variables.null"));
  else if (row.target && row.fold !== "open") reasons.push(row.target);
  else if (row.ty) reasons.push(row.ty);
  if (row.doubt === "unset") reasons.push(t("doubt.unset"));
  if (!row.subject) reasons.push(t("doubt.noPlace"));
  return reasons.join(", ");
}

function AskButton({ row }: { row: Row }) {
  const { t } = useText();
  const debug = useDebugger();
  const leaving = useLeaving<HTMLButtonElement>();
  const question = t("variables.ask", { label: row.label });
  return (
    <button
      ref={leaving}
      type="button"
      className="button button-icon"
      aria-label={question}
      title={question}
      onClick={() => {
        debug.askRow(row);
      }}
    >
      <AskIcon />
    </button>
  );
}

function VariableRow({ row, chosen }: { row: Row; chosen: boolean }) {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const { label, fold, missing } = row;
  const dead = missing !== null || row.hidden;
  return (
    <div
      className={`grid min-h-9 grid-cols-[86px_minmax(0,1fr)_28px] items-center gap-2 border-t border-rule px-5 py-[3px] ${chosen ? "bg-hover inset-ring inset-ring-edge" : ""}`}
    >
      <span className="flex min-w-0 items-start gap-0.5" style={{ paddingLeft: Math.max(0, row.depth - 1) * 8 }}>
        {fold !== "none" && (
          <button
            type="button"
            className="-ml-4 w-3.5 flex-none leading-[18px] text-quiet hover:text-ink"
            aria-expanded={fold === "open"}
            aria-label={t("variables.open", { label })}
            onClick={() => {
              debug.fold(label, fold === "closed");
            }}
          >
            <span className="inline-block align-middle">
              <Icon shape={fold === "open" ? "open" : "forward"} />
            </span>
          </button>
        )}
        <button
          type="button"
          className="min-w-0 text-left text-[13px] leading-[18px] font-bold wrap-anywhere not-aria-disabled:hover:underline"
          aria-pressed={chosen}
          title={t("variables.pick", { label })}
          {...usable(!dead, () => {
            debug.select(label);
          })}
        >
          {label}
        </button>
      </span>
      <span className="min-w-0">
        <span
          className={`line-clamp-2 text-[13px] leading-[17px] wrap-anywhere ${row.outside ? "font-bold text-bad" : dead ? "text-quiet" : ""}`}
        >
          {missing ? t(`missing.${missing}`) : row.head}
        </span>
        <span className="line-clamp-2 text-[12px] leading-[15px] wrap-anywhere text-quiet">{noteOf(text, row)}</span>
      </span>
      {row.subject && !dead && <AskButton row={row} />}
    </div>
  );
}

const isChosen = (row: Row, chosen: Row | null): boolean => row.label === chosen?.label && !row.hidden;

/** More rows than this get a scroller of their own, in which only the visible ones are in the page. */
const mostRows = 200;

function LongList({ rows, chosen, title }: { rows: readonly Row[]; chosen: Row | null; title: string }) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 40,
    overscan: 10,
  });
  const at = rows.findIndex((row) => isChosen(row, chosen));
  useEffect(() => {
    if (at >= 0) list.scrollToIndex(at);
  }, [list, at]);
  return (
    <div ref={scroller} className="scroll h-[360px] font-mono" tabIndex={0} role="region" aria-label={title}>
      <ul className="relative" style={{ height: list.getTotalSize() }}>
        {list.getVirtualItems().map(({ index, start }) => {
          const row = rows[index];
          return (
            row && (
              <li
                key={index}
                ref={list.measureElement}
                data-index={index}
                className="absolute inset-x-0 top-0"
                style={{ transform: `translateY(${String(start)}px)` }}
              >
                <VariableRow row={row} chosen={index === at} />
              </li>
            )
          );
        })}
      </ul>
    </div>
  );
}

export function Variables() {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const moment = useDebuggerState((state) => state.moment);
  const memory = useDebuggerState((state) => state.memory);
  const symbols = useDebuggerState((state) => state.overview.symbols);
  useDebuggerState((state) => state.selected);
  const rows = useDebuggerState(() => debug.rows());
  if (!moment) return null;
  const frame = moment.state.frames[moment.frame];
  if (!frame) {
    return (
      <section className="px-5">
        <h2 className="pb-1.5">{t("variables.ended")}</h2>
        <p className="text-[13px] leading-[19px] text-quiet">{t("variables.endedBody")}</p>
      </section>
    );
  }
  const chosen = debug.chosen();
  const title = t(symbols ? "variables.title" : "variables.slots", { function: functionName(text, frame) });
  return (
    <section>
      <h2 className="px-5 pb-1.5">{title}</h2>
      {rows.length > mostRows ? (
        <LongList rows={rows} chosen={chosen} title={title} />
      ) : (
        <ul className="font-mono">
          {rows.map((row, index) => (
            <li key={index}>
              <VariableRow row={row} chosen={isChosen(row, chosen)} />
            </li>
          ))}
        </ul>
      )}
      {rows.length === 0 && (
        <p className="px-5 text-[13px] leading-[19px] text-quiet">{t("variables.none")}</p>
      )}
      {!memory && (
        <div className="px-5 pt-2.5 pb-1">
          <button
            type="button"
            className="button button-main max-w-full"
            {...usable(Boolean(chosen?.subject), () => {
              debug.askChosen();
            })}
          >
            <AskIcon />
            <span className="truncate">
              {chosen ? t("variables.ask", { label: chosen.label }) : t("variables.askNothing")}
            </span>
            <KeyHint>W</KeyHint>
          </button>
        </div>
      )}
    </section>
  );
}
