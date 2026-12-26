import type { RequestError } from "../api/client.ts";
import type { FrameView } from "../bindings/FrameView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { StateView } from "../bindings/StateView.ts";
import { numberedFunction } from "../debugger/frames.ts";
import { hex, readable } from "../format.ts";
import type { MessageKey, Text, Values } from "../i18n/index.ts";

/** The name of a function as a text shows it. */
export function functionName({ t }: Text, frame: Pick<FrameView, "function">): string {
  const number = numberedFunction(frame);
  return number === null ? `${readable(frame.function)}()` : t("function.numbered", { number });
}

/** The function and the line, or the offset if there is no line. */
export function placeName(text: Text, frame: FrameView | undefined): string {
  if (!frame) return "";
  const { t } = text;
  const values = { function: functionName(text, frame), offset: hex(frame.offset, 4) };
  return frame.line === null ? t("place.offset", values) : t("place.line", { ...values, line: String(frame.line) });
}

/** Why the program ended. For the trap also the instruction counts. */
export function reason({ t }: Text, { outcome }: Overview, last: StateView | null): string {
  switch (outcome?.kind) {
    case "trapped":
      if (outcome.trap === "memoryOutOfBounds" && last?.access) {
        return t(last.access.write ? "trap.writeOutside" : "trap.readOutside");
      }
      return t(`trap.${outcome.trap}`);
    case "exited":
      return t("outcome.exited", { code: String(outcome.code) });
    default:
      return t("outcome.returned");
  }
}

export const byteCount = ({ t }: Text, count: number): string => t("say.bytes", { count });

/** A message with what belongs to it. The server sends numbers as plain digits. */
export function message({ t, number }: Text, key: MessageKey, values: Values): string {
  const shown = Object.entries(values).map(([name, value]) => {
    if (typeof value === "number") return [name, value];
    return [name, /^\d{5,15}$/.test(value) ? number(Number(value)) : readable(value)];
  });
  return t(key, Object.fromEntries(shown) as Values);
}

/** Why a request failed. */
export const failure = (text: Text, { messageKey, details }: Pick<RequestError, "messageKey" | "details">): string =>
  message(text, messageKey, details);
