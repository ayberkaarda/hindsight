import { describe, expect, it } from "vitest";
import en from "./en.json";
import { initialLanguage, translate } from "./index.ts";
import tr from "./tr.json";

const placeholders = (text: string) => [...text.matchAll(/\{\w+\}/g)].map(([name]) => name).sort();

describe("translations", () => {
  it("have the same keys and placeholders", () => {
    expect(Object.keys(tr)).toEqual(Object.keys(en));
    for (const [key, text] of Object.entries(en)) {
      expect(placeholders(tr[key as keyof typeof tr]), key).toEqual(placeholders(text));
    }
  });

  it("choose the stored language first, then the browser's, then English", () => {
    expect(initialLanguage("tr", ["en-US"])).toBe("tr");
    expect(initialLanguage("xx", ["de-DE", "tr-TR", "en"])).toBe("tr");
    expect(initialLanguage(null, ["de"])).toBe("en");
  });

  it("find a text in both languages", () => {
    expect(translate("en", "empty.title")).toBe("No recording is open");
    expect(translate("tr", "empty.title")).toBe("Açık bir kayıt yok");
  });
});
