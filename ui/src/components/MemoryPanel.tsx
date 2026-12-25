import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { RequestError } from "../api/client.ts";
import { memoryBytes, type MemoryRange } from "../debugger/debugger.ts";
import { hex, hexByte, hexBytes, isPrintable, letters, littleEndian, parseAddress, parseBytes } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useLeaving } from "./buttons.ts";
import { useAnswer, useLag, useWindowWidth } from "./hooks.ts";
import { AskIcon } from "./icons.tsx";
import { failure } from "./names.ts";
import { KeyHint } from "./Toolbar.tsx";

function AddressField({ range, size }: { range: MemoryRange; size: number }) {
  const { t } = useText();
  const debug = useDebugger();
  const [typed, setTyped] = useState<string | null>(null);
  const [wrong, setWrong] = useState(false);
  return (
    <form
      className="flex flex-wrap items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        const address = parseAddress(typed ?? hex(range.start), size);
        setWrong(address === null);
        if (address === null) return;
        debug.goToMemory(address, size);
        setTyped(null);
      }}
    >
      <label className="flex items-center gap-2 text-small">
        {t("memory.address")}
        <input
          className="field w-[112px] font-mono"
          autoComplete="off"
          spellCheck={false}
          value={typed ?? hex(range.start)}
          aria-invalid={wrong}
          aria-describedby={wrong ? "address-error" : undefined}
          onChange={(event) => {
            setTyped(event.target.value);
            setWrong(false);
          }}
          onKeyDown={(event) => {
            if (event.key !== "Escape" || typed === null) return;
            event.preventDefault();
            setTyped(null);
            setWrong(false);
          }}
        />
      </label>
      <button className="button">{t("memory.go")}</button>
      {([-64, 64] as const).map((by) => (
        <button
          key={by}
          type="button"
          className="button"
          title={t(by < 0 ? "memory.up" : "memory.down")}
          onClick={() => {
            debug.changeMemory({ top: range.top + by });
          }}
        >
          {by < 0 ? "−64" : "+64"} <span className="sr-only">{t(by < 0 ? "memory.up" : "memory.down")}</span>
        </button>
      ))}
      {wrong && (
        <p id="address-error" role="alert" className="border border-bad bg-bad-ground px-2 py-1 text-small">
          {t("memory.error", { last: hex(size - 1) })}
        </p>
      )}
    </form>
  );
}

/** `top` and `bytes` are what is there, `range` is what the user wants and can be ahead of it. */
function Bytes({ range, top, bytes, size }: { range: MemoryRange; top: number; bytes: readonly number[]; size: number }) {
  const { t } = useText();
  const debug = useDebugger();
  const access = useDebuggerState((state) => state.moment?.state.access ?? null);
  const perRow = useWindowWidth() < 560 ? 8 : 16;
  const grid = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  const { start, length } = range;
  const visible = start >= top && start < top + bytes.length;
  const focusable = visible ? start : top;

  const move = (event: KeyboardEvent) => {
    const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -perRow, ArrowDown: perRow }[event.key];
    if (by === undefined || event.altKey) return;
    event.preventDefault();
    // A key that is held down is faster than the server, so count from where the user wants to be.
    const wanted = debug.get().memory ?? range;
    const last = wanted.top + memoryBytes;
    const next = (wanted.start >= wanted.top && wanted.start < last ? wanted.start : wanted.top) + by;
    if (next < 0 || next + length > size) return;
    const outside = next < wanted.top ? -perRow : next >= last ? perRow : 0;
    moved.current = true;
    debug.changeMemory({ start: next, top: wanted.top + outside });
  };
  useEffect(() => {
    if (!moved.current || !visible) return;
    moved.current = false;
    grid.current?.querySelector<HTMLElement>('[tabindex="0"]')?.focus();
  }, [visible, start, top]);

  return (
    <div ref={grid} role="group" aria-label={t("memory.bytes")} className="scroll mt-1.5 font-mono text-small" onKeyDown={move}>
      {Array.from({ length: Math.ceil(bytes.length / perRow) }, (_, row) => {
        const address = top + row * perRow;
        const part = bytes.slice(row * perRow, (row + 1) * perRow);
        return (
          <div key={row} className="flex w-max items-center leading-[21px]">
            <span className="w-[92px] text-quiet slim:w-[80px]">{hex(address)}</span>
            {part.map((byte, index) => {
              const at = address + index;
              const used = access && at >= access.start && at < access.start + access.length;
              const values = { address: hex(at), value: hexByte(byte) };
              const name = !used ? "memory.byte" : access.write ? "memory.written" : "memory.read";
              return (
                <button
                  key={index}
                  type="button"
                  tabIndex={at === focusable ? 0 : -1}
                  className={`byte ${index === 8 ? "ml-4" : ""} ${byte === 0 ? "byte-zero" : ""} ${used ? (access.write ? "byte-written" : "byte-read") : ""}`}
                  aria-pressed={at >= start && at < start + length}
                  aria-label={t(name, values)}
                  onClick={() => {
                    debug.changeMemory({ start: at });
                  }}
                >
                  {hexByte(byte)}
                </button>
              );
            })}
            <span className="ml-5 whitespace-pre slim:ml-1.5" aria-hidden="true">
              {part.map((byte) => (isPrintable(byte) ? String.fromCharCode(byte) : "·")).join("")}
            </span>
          </div>
        );
      })}
    </div>
  );
}

function Chosen({ range: { start, length }, bytes, error, size }: {
  range: MemoryRange;
  bytes: readonly number[] | null;
  error: RequestError | null;
  size: number;
}) {
  const text = useText();
  const { t, number } = text;
  const debug = useDebugger();
  const value = bytes && Number(littleEndian(bytes));
  return (
    <div className="flex-[0_1_352px] border-l border-rule px-5 pt-2 pb-2.5 narrow:flex-[1_1_100%] narrow:border-t narrow:border-l-0">
      <h2>{t(length === 1 ? "memory.one" : "memory.four", { address: hex(start) })}</h2>
      <fieldset className="mt-1 flex gap-5 text-small">
        <legend className="sr-only">{t("memory.size")}</legend>
        {([1, 4] as const).map((count) => (
          <label key={count} className="flex items-center gap-1.5">
            <input
              type="radio"
              name="size"
              className="size-[14px] accent-now"
              checked={length === count}
              onChange={() => {
                debug.changeMemory({ length: count });
              }}
            />
            {t(count === 1 ? "memory.size1" : "memory.size4")}
          </label>
        ))}
      </fieldset>
      {!bytes && error && <p className="mt-1.5 text-small text-quiet">{failure(text, error)}</p>}
      {bytes && value !== null && (
        <dl className="mt-1.5 grid grid-cols-[92px_minmax(0,1fr)] gap-x-2 text-small leading-[19px] [&>dd]:font-mono [&>dt]:text-quiet">
          <dt>{t("memory.raw")}</dt>
          <dd>{hexBytes(bytes)}</dd>
          <dt>{t("memory.number")}</dt>
          <dd>{number(value)}</dd>
          <dt>{t("memory.text")}</dt>
          <dd>{letters(bytes)}</dd>
          {length === 4 && (
            <>
              <dt>{t("memory.pointer")}</dt>
              <dd>{t(value < size ? "memory.inside" : "memory.outside", { address: hex(value) })}</dd>
            </>
          )}
        </dl>
      )}
      <button
        type="button"
        className="button button-main mt-2"
        onClick={() => {
          debug.askMemory();
        }}
      >
        <AskIcon />
        {t("memory.ask")}
        <KeyHint>W</KeyHint>
      </button>
    </div>
  );
}

export function MemoryPanel({ range }: { range: MemoryRange }) {
  const text = useText();
  const { t, number } = text;
  const leaving = useLeaving<HTMLElement>();
  const position = useDebuggerState((state) => state.position);
  const tick = useDebuggerState((state) => state.moment?.state.tick ?? null);
  const largest = useDebuggerState((state) => state.overview.memory);
  const { top, start, length } = range;
  const key = tick === null ? null : `${String(tick)}/${String(top)}`;
  const rows = useAnswer(key, async (reader, signal) => ({
    tick,
    ...(await reader.memory(tick ?? 0, top, memoryBytes, signal)),
  }));
  const view = rows?.value;
  const bytes = view ? parseBytes(view.bytes) : [];
  // Bytes outside of the rows need a request of their own.
  const inside = start >= top && start + length <= top + memoryBytes;
  const chosenKey = tick === null || inside ? null : `${String(tick)}/${String(start)}/${String(length)}`;
  const chosen = useAnswer(chosenKey, (reader, signal) => reader.memory(tick ?? 0, start, length, signal));
  const at = view ? start - view.start : -1;
  const chosenBytes = at >= 0 && at + length <= bytes.length ? bytes.slice(at, at + length) : null;
  const other = chosen?.key === chosenKey ? chosen : null;
  const behind = useLag(rows?.key !== key || tick !== position);
  // The memory can be smaller at an earlier tick.
  const size = view?.size ?? largest;
  return (
    <section
      ref={leaving}
      aria-label={t("memory.title")}
      aria-busy={behind}
      className={`relative flex flex-none flex-wrap border-t border-rule ${behind ? "stale" : ""}`}
    >
      <div className="min-w-0 flex-[1_1_560px] px-(--side) pt-2 pb-2.5">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
          <h2>{t("memory.title")}</h2>
          <AddressField range={range} size={size} />
        </div>
        {view && <Bytes range={range} top={view.start} bytes={bytes} size={size} />}
        {rows?.error && <p className="mt-2 text-small">{failure(text, rows.error)}</p>}
      </div>
      <Chosen
        range={range}
        size={size}
        bytes={chosenBytes ?? (other?.value ? parseBytes(other.value.bytes) : null)}
        error={other?.error ?? null}
      />
      {behind && tick === position && (
        <p role="status" className="note-stale">
          {view && view.tick !== position ? t("stale.tick", { tick: number(view.tick ?? 0) }) : t("memory.loading")}
        </p>
      )}
    </section>
  );
}
