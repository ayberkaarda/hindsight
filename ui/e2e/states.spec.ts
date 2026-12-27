import type { Page } from "@playwright/test";
import { expect, expectAccessible, test } from "./hindsight.ts";
import { recordings as files } from "./recordings.ts";
import en from "../src/i18n/en.json" with { type: "json" };
import tr from "../src/i18n/tr.json" with { type: "json" };

type Texts = typeof en;

interface Scene {
  name: string;
  recording?: keyof typeof files;
  source?: boolean;
  prepare?: (page: Page, texts: Texts) => Promise<void>;
}

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

async function toCrash(page: Page, texts: Texts): Promise<void> {
  await button(page, texts["about.toCrash"]).click();
  await expect(page.getByText(texts["variables.title"].replace("{function}", "find()"))).toBeVisible();
}

const scenes: Scene[] = [
  { name: "no recording" },
  { name: "a file from another version", recording: "newer" },
  {
    name: "loading",
    recording: "demo",
    prepare: async (page, texts) => {
      await page.route("**/api/recording", () => undefined);
      await page.reload();
      await expect(page.getByRole("heading", { name: texts["loading.title"] })).toBeVisible();
    },
  },
  {
    name: "about the recording",
    recording: "demo",
    prepare: async (page) => {
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(/find\(\)/);
    },
  },
  {
    name: "about the recording without its last state",
    recording: "demo",
    prepare: async (page, texts) => {
      await page.route("**/api/state*", () => undefined);
      await page.reload();
      await expect(page.getByText(texts["about.private"])).toBeVisible();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(texts["about.trappedOnly"]);
    },
  },
  { name: "the crash", recording: "demo", prepare: toCrash },
  {
    name: "an answer",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.keyboard.press("w");
      await expect(page.getByRole("heading", { name: texts["answer.title"] })).toBeVisible();
    },
  },
  {
    name: "the end of a program that returned",
    recording: "ended",
    prepare: async (page, texts) => {
      await button(page, texts["about.toEnd"]).click();
      await expect(page.getByText(texts["source.endedBody"])).toBeVisible();
      await expectAccessible(page);
      await page.keyboard.press("i");
      await expect(page.getByText(texts["code.none"])).toBeVisible();
    },
  },
  {
    name: "a query and its end",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.route("**/api/jump", () => undefined);
      await page.route("**/api/progress/*", (route) => route.fulfill({ json: { done: 7, total: 17, waiting: false } }));
      await page.keyboard.press("w");
      await expect(page.getByText(texts["query.title"]).first()).toBeVisible();
      await expectAccessible(page);
      await page.keyboard.press("Escape");
      await expect(button(page, texts["query.again"])).toBeVisible();
    },
  },
  {
    name: "waiting for a state",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.route("**/api/state*", () => undefined);
      await page.keyboard.press("Home");
      await expect(page.getByText(texts["stale.tick"].split(" {")[0]?.split("{")[0] ?? "").first()).toBeVisible();
    },
  },
  {
    name: "memory and all keys",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.keyboard.press("m");
      await expect(page.getByRole("heading", { name: texts["memory.title"], exact: true })).toBeVisible();
      await expectAccessible(page);
      await page.keyboard.press("?");
      await expect(page.getByRole("dialog")).toBeVisible();
    },
  },
  {
    name: "internals",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.keyboard.press("i");
      await expect(page.getByRole("heading", { name: texts["code.registers"] })).toBeVisible();
    },
  },
  {
    name: "a server that fails",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.keyboard.press("m");
      await expect(page.getByRole("heading", { name: texts["memory.title"], exact: true })).toBeVisible();
      await page.route("**/api/memory*", (route) =>
        route.fulfill({ status: 500, json: { code: "internal", messageKey: "error.internal", details: {} } }),
      );
      await page.keyboard.press("w");
      await expect(page.getByText(texts["error.internal"]).nth(2)).toBeVisible();
    },
  },
  {
    name: "a source file that is missing",
    recording: "demo",
    source: false,
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await expect(page.getByRole("heading", { name: texts["source.missing"] })).toBeVisible();
      await expect(page.locator("pre")).toHaveText(`hindsight serve ${files.demo} --source FOLDER`);
    },
  },
  {
    name: "a program without debug information",
    recording: "stripped",
    prepare: async (page, texts) => {
      await button(page, texts["about.toCrash"]).click();
      await expect(page.getByText(texts["symbols.title"])).toBeVisible();
      await page.keyboard.press("w");
      await expect(page.getByRole("heading", { name: texts["answer.title"] })).toBeVisible();
    },
  },
  {
    name: "a damaged file",
    recording: "damaged",
    prepare: async (page, texts) => {
      await expect(page.getByText(texts["damage.title"])).toBeVisible();
      await expectAccessible(page);
      await button(page, texts["about.toLast"]).click();
      await expect(page.getByText(texts["damage.missing"], { exact: true })).toBeVisible();
    },
  },
];

for (const [language, texts] of Object.entries({ en, tr })) {
  for (const { name, recording, source = true, prepare } of scenes) {
    test(`${name} is accessible and fits a phone (${language})`, async ({ page, serve }) => {
      await page.addInitScript((code) => {
        localStorage.setItem("hindsight.language", code);
      }, language);
      await page.goto(await serve(recording, { source }));
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await prepare?.(page, texts);
      await expectAccessible(page);
      await page.setViewportSize({ width: 390, height: 844 });
      await expectAccessible(page);
      const excess = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      expect(excess).toBe(0);
    });
  }
}
