import { rowsOf, type Row } from "../debugger/values.ts";
import { useText, type Text } from "../i18n/index.ts";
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

function VariableRow({ row, chosen }: { row: Row; chosen: boolean }) {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const { label, fold, missing } = row;
  const dead = missing !== null || row.hidden;
  const question = t("variables.ask", { label });
  return (
    <li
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
          className="min-w-0 text-left text-[13px] leading-[18px] font-bold wrap-anywhere enabled:hover:underline"
          aria-pressed={chosen}
          disabled={dead}
          title={t("variables.pick", { label })}
          onClick={() => {
            debug.select(label);
          }}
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
      {row.subject && !dead && (
        <button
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
      )}
    </li>
  );
}

export function Variables() {
  const text = useText();
  const { t } = text;
  const debug = useDebugger();
  const moment = useDebuggerState((state) => state.moment);
  const folds = useDebuggerState((state) => state.folds);
  const memory = useDebuggerState((state) => state.memory);
  const symbols = useDebuggerState((state) => state.overview.symbols);
  useDebuggerState((state) => state.selected);
  if (!moment) return null;
  const rows = rowsOf(moment.variables, folds);
  const chosen = debug.chosen();
  const frame = moment.state.frames[moment.frame];
  return (
    <section>
      <h2 className="px-5 pb-1.5">
        {t(symbols ? "variables.title" : "variables.slots", { function: frame ? functionName(text, frame) : "" })}
      </h2>
      <ul className="font-mono">
        {rows.map((row, index) => (
          <VariableRow key={index} row={row} chosen={row.label === chosen?.label && !row.hidden} />
        ))}
      </ul>
      {rows.length === 0 && (
        <p className="px-5 text-[13px] leading-[19px] text-quiet">{t("variables.none")}</p>
      )}
      {!memory && (
        <div className="px-5 pt-2.5 pb-1">
          <button
            type="button"
            className="button button-main max-w-full"
            disabled={!chosen?.subject}
            onClick={() => {
              debug.askChosen();
            }}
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
