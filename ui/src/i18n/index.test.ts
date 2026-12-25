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

  it("choose the word that fits the number", () => {
    const { t } = textIn("en");
    expect(t("about.ticks", { ticks: 1 })).toBe("1 tick");
    expect(t("about.ticks", { ticks: 1692 })).toBe("1,692 ticks");
    expect(t("say.bytes", { count: 1 })).toBe("1 byte");
    expect(t("error.outsideMemory", { size: "1" })).toContain("has 1 byte at");
    expect(textIn("tr").t("about.ticks", { ticks: 1 })).toBe("1 adım");
  });

  it("keep names that run from right to left together", () => {
    const { t } = textIn("en");
    expect(t("about.opened", { name: "\u05d0" })).toBe("\u2068\u05d0\u2069, opened read only");
    expect(t("about.opened", { name: "a" })).toBe("a, opened read only");
  });

  it("write numbers the way the language does", () => {
    expect(textIn("en").t("title.moving", { tick: 1234567 })).toBe("Moving to tick 1,234,567");
    expect(textIn("tr").t("title.moving", { tick: 1234567 })).toContain("1.234.567");
  });
});
