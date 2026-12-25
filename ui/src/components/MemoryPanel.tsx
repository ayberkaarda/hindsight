import { useRef, useState, type KeyboardEvent } from "react";
import { memoryBytes, type MemoryRange } from "../debugger/debugger.ts";
import { hex, hexByte, hexBytes, isPrintable, letters, littleEndian, parseAddress, parseBytes } from "../format.ts";
import { useText } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useAnswer, useWindowWidth } from "./hooks.ts";
import { AskIcon } from "./icons.tsx";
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
        debug.goToMemory(address);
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

function Bytes({ range, bytes }: { range: MemoryRange; bytes: readonly number[] }) {
  const { t } = useText();
  const debug = useDebugger();
  const access = useDebuggerState((state) => state.moment?.state.access ?? null);
  const perRow = useWindowWidth() < 560 ? 8 : 16;
  const grid = useRef<HTMLDivElement>(null);
  const { top, start, length } = range;
  const visible = start >= top && start < top + bytes.length;
  const focusable = visible ? start : top;

  const move = (event: KeyboardEvent) => {
    const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -perRow, ArrowDown: perRow }[event.key];
    if (by === undefined || event.altKey) return;
    event.preventDefault();
    const next = focusable + by;
    if (next < 0 || next + length > debug.get().overview.memory) return;
    const outside = next < top ? -perRow : next >= top + bytes.length ? perRow : 0;
    debug.changeMemory({ start: next, top: top + outside });
    // The button exists after the next picture if the rows moved.
    requestAnimationFrame(() => grid.current?.querySelector<HTMLElement>('[tabindex="0"]')?.focus());
  };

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

function Chosen({ range: { start, length }, bytes, size }: { range: MemoryRange; bytes: readonly number[] | null; size: number }) {
  const { t, number } = useText();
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
  const { t } = useText();
  const tick = useDebuggerState((state) => state.moment?.state.tick ?? null);
  const largest = useDebuggerState((state) => state.overview.memory);
  const { top, start, length } = range;
  const key = tick === null ? null : `${String(tick)}/${String(top)}`;
  const rows = useAnswer(key, (reader, signal) => reader.memory(tick ?? 0, top, memoryBytes, signal));
  const chosenKey = tick === null ? null : `${String(tick)}/${String(start)}/${String(length)}`;
  const chosen = useAnswer(chosenKey, (reader, signal) => reader.memory(tick ?? 0, start, length, signal));
  const view = rows?.value;
  // The memory can be smaller at an earlier tick.
  const size = view?.size ?? largest;
  return (
    <section aria-label={t("memory.title")} className="flex flex-none flex-wrap border-t border-rule">
      <div className="min-w-0 flex-[1_1_560px] px-(--side) pt-2 pb-2.5">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
          <h2>{t("memory.title")}</h2>
          <AddressField range={range} size={size} />
        </div>
        {view && <Bytes range={{ ...range, top: view.start }} bytes={parseBytes(view.bytes)} />}
        {rows?.error && <p className="mt-2 text-small">{t(rows.error.messageKey, rows.error.details)}</p>}
      </div>
      <Chosen range={range} size={size} bytes={chosen?.value ? parseBytes(chosen.value.bytes) : null} />
    </section>
  );
}
