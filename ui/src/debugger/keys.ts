import type { Step } from "../bindings/Step.ts";

/** Everything that a key can do. */
export type Command =
  | Step
  | "tickBack"
  | "tick"
  | "start"
  | "end"
  | "breakpoint"
  | "jumpBack"
  | "jumpForward"
  | "goto"
  | "ask"
  | "memory"
  | "internals"
  | "keys"
  | "escape";

type Pressed = Pick<KeyboardEvent, "key" | "shiftKey" | "ctrlKey" | "altKey" | "metaKey">;

/** Where the focus is: in a field that takes text, in the source, or somewhere else. */
export type Focus = "field" | "source" | "other";

const letters: Readonly<Record<string, Command>> = {
  ",": "tickBack",
  ".": "tick",
  g: "goto",
  w: "ask",
  m: "memory",
  i: "internals",
  // The Turkish keyboard has the letter i twice, with and without a dot.
  ı: "internals",
  İ: "internals",
  "?": "keys",
};

export function commandOf({ key, shiftKey, ctrlKey, altKey, metaKey }: Pressed, focus: Focus): Command | null {
  if (metaKey) return null;
  if (altKey) return key === "ArrowLeft" ? "jumpBack" : key === "ArrowRight" ? "jumpForward" : null;
  switch (key) {
    case "Escape":
      return "escape";
    case "F5":
      return ctrlKey ? null : shiftKey ? "runBack" : "run";
    case "F9":
      return "breakpoint";
    case "F10":
      return shiftKey ? "lineBack" : "line";
    case "F11":
      return ctrlKey ? (shiftKey ? "outBack" : "out") : shiftKey ? "intoBack" : "into";
  }
  if (focus === "field" || ctrlKey) return null;
  if (key === "Home" || key === "End") return focus === "source" ? null : key === "Home" ? "start" : "end";
  return letters[key] ?? letters[key.toLowerCase()] ?? null;
}
