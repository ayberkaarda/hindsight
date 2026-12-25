import type { FrameView } from "../bindings/FrameView.ts";
import type { Overview } from "../bindings/Overview.ts";
import type { StateView } from "../bindings/StateView.ts";
import { numberedFunction } from "../debugger/frames.ts";
import { hex } from "../format.ts";
import type { Text } from "../i18n/index.ts";

/** The name of a function as a text shows it. */
export function functionName({ t }: Text, frame: Pick<FrameView, "function">): string {
  const number = numberedFunction(frame);
  return number === null ? `${frame.function}()` : t("function.numbered", { number });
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

export const byteCount = ({ t }: Text, count: number): string => t(count === 1 ? "say.byte" : "say.bytes", { count });
