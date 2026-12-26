import type { Reader } from "../api/reader.ts";
import type { StateView } from "../bindings/StateView.ts";
import { readBytes } from "../debugger/facts.ts";
import { hex, hexBytes } from "../format.ts";
import { useText, type Text } from "../i18n/index.ts";
import { useDebugger, useDebuggerState } from "./context.ts";
import { useAnswer } from "./hooks.ts";
import { byteCount, functionName } from "./names.ts";

function explain(text: Text, state: StateView, crashed: boolean, memory: number, bytes: readonly number[] | null): string {
  const { t } = text;
  const { access, frames } = state;
  const [frame, caller] = frames;
  if (access) {
    const values = { bytes: byteCount(text, access.length), address: hex(access.start), end: hex(memory) };
    if (crashed) return t(access.write ? "say.trapWrite" : "say.trapRead", values);
    if (!bytes) return t(access.write ? "say.writeLong" : "say.readLong", values);
    return t(access.write ? "say.write" : "say.read", { ...values, value: hexBytes(bytes) });
  }
  if (!frame) return "";
  if (frame.instruction.startsWith("call import")) return t("say.host");
  if (frame.instruction.startsWith("call")) return t("say.call");
  if (frame.instruction.startsWith("return") && caller) return t("say.return", { function: functionName(text, caller) });
  return "";
}

/** Says in words what the next instruction does. */
export function Footer() {
  const text = useText();
  const debug = useDebugger();
  const overview = useDebuggerState((state) => state.overview);
  const state = useDebuggerState(({ moment }) => moment?.state ?? null);
  const frame = state?.frames[0];
  const key = state && String(state.tick);
  const read = useAnswer(key, (reader: Reader, signal) => {
    const access = state?.access;
    if (!access || access.length > 8) return Promise.resolve(null);
    return readBytes(reader, overview, Math.min(overview.end, state.tick + (access.write ? 1 : 0)), access, signal);
  });
  const crashed = state?.tick === debug.crash();
  return (
    <footer aria-label={text.t("status.label")} className="flex min-h-[29px] flex-none flex-wrap items-center gap-x-2.5 bg-raised px-(--side) py-1 text-small">
      {state && frame && (
        <>
          <span className="font-mono text-quiet">{hex(frame.offset, 4)}</span>
          <b className="font-mono">{frame.instruction}</b>
          <span className="text-quiet">
            {explain(text, state, crashed, overview.memory, read?.key === key ? read.value : null)}
          </span>
        </>
      )}
    </footer>
  );
}
