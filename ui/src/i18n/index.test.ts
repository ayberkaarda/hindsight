import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import en from "./en.json";
import { initialLanguage, textIn } from "./index.ts";
import tr from "./tr.json";

const placeholders = (text: string) => [...new Set([...text.matchAll(/\{\w+\}/g)].map(([name]) => name))].sort();

describe("translations", () => {
  it("have the same keys and placeholders", () => {
    expect(Object.keys(tr)).toEqual(Object.keys(en));
    for (const [key, text] of Object.entries(en)) {
      expect(placeholders(tr[key as keyof typeof tr]), key).toEqual(placeholders(text));
    }
  });

  it("explain every error of the server", () => {
    const server = readFileSync(join(import.meta.dirname, "../../../crates/hs-server/src/error.rs"), "utf8");
    const keys = [...server.matchAll(/"(error\.\w+)"/g)].map(([, key]) => key);
    expect(keys.length).toBeGreaterThan(20);
    expect(Object.keys(en)).toEqual(expect.arrayContaining(keys));
  });

  it("choose the stored language first, then the browser's, then English", () => {
    expect(initialLanguage("tr", ["en-US"])).toBe("tr");
    expect(initialLanguage("xx", ["de-DE", "tr-TR", "en"])).toBe("tr");
    expect(initialLanguage(null, ["de"])).toBe("en");
  });

  it("write numbers the way the language does", () => {
    expect(textIn("en").t("title.moving", { tick: 1234567 })).toBe("Moving to tick 1,234,567");
    expect(textIn("tr").t("title.moving", { tick: 1234567 })).toContain("1.234.567");
  });
});
