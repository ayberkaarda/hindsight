import { describe, expect, it } from "vitest";
import { commandOf } from "./keys.ts";

const press = (keys: string, focus: "field" | "source" | "other" = "other") => {
  const parts = keys.split("+");
  return commandOf(
    {
      key: parts.at(-1) ?? "",
      shiftKey: parts.includes("Shift"),
      ctrlKey: parts.includes("Ctrl"),
      altKey: parts.includes("Alt"),
      metaKey: parts.includes("Meta"),
    },
    focus,
  );
};

describe("keys", () => {
  it.each([
    ["F5", "run"],
    ["Shift+F5", "runBack"],
    ["F10", "line"],
    ["Shift+F10", "lineBack"],
    ["F11", "into"],
    ["Shift+F11", "intoBack"],
    ["Ctrl+F11", "out"],
    ["Ctrl+Shift+F11", "outBack"],
    [",", "tickBack"],
    [".", "tick"],
    ["Home", "start"],
    ["End", "end"],
    ["Alt+ArrowLeft", "jumpBack"],
    ["Shift+?", "keys"],
    ["W", "ask"],
    ["i", "internals"],
    ["I", "internals"],
    ["ı", "internals"],
    ["İ", "internals"],
    ["M", "memory"],
    ["G", "goto"],
    ["Ctrl+F5", null],
    ["Ctrl+w", null],
    ["Meta+w", null],
    ["Alt+w", null],
    ["x", null],
  ])("%s", (keys, command) => {
    expect(press(keys)).toBe(command);
  });

  it("leave a field alone, except for those that never write", () => {
    expect(press("w", "field")).toBeNull();
    expect(press("Home", "field")).toBeNull();
    expect(press("F10", "field")).toBe("line");
    expect(press("Escape", "field")).toBe("escape");
  });

  it("leave the caret in the source alone", () => {
    expect(press("Home", "source")).toBeNull();
    expect(press("w", "source")).toBe("ask");
  });
});
