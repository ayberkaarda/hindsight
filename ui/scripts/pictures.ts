// Takes the pictures of the README in English and Turkish from the real
// interface: node ui/scripts/pictures.ts
// Needs the release executable, `node scripts/demo.mjs` and the recordings of `just e2e`.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium, type Browser, type Page } from "@playwright/test";
import { recordings, root, sources } from "../e2e/recordings.ts";
import en from "../src/i18n/en.json" with { type: "json" };
import tr from "../src/i18n/tr.json" with { type: "json" };

type Texts = typeof en;

interface Picture {
  file: string;
  recording: keyof typeof recordings;
  phone?: boolean;
  prepare?: (page: Page, texts: Texts) => Promise<void>;
}

const file = process.platform === "win32" ? "hindsight.exe" : "hindsight";
const executable = join(root, "target/release", file);
const title = (page: Page) => page.getByRole("heading", { level: 1 });

async function toCrash(page: Page, texts: Texts): Promise<void> {
  await page.getByRole("button", { name: texts["about.toCrash"], exact: true }).click();
  await page.getByText(texts["variables.title"].replace("{function}", "find()")).waitFor();
}

/** Asks who wrote the marked value and waits for the next answer. */
async function ask(page: Page, line: RegExp): Promise<void> {
  const before = await title(page).textContent();
  await page.keyboard.press("w");
  await page.waitForFunction((old) => document.querySelector("h1")?.textContent !== old, before);
  await title(page).filter({ hasText: line }).waitFor();
}

async function toCause(page: Page, texts: Texts): Promise<void> {
  await toCrash(page, texts);
  await ask(page, /38/);
  await ask(page, /38/);
  await page.getByRole("button", { name: "n->next", exact: true }).first().click();
  await ask(page, /48/);
}

const pictures: Picture[] = [
  { file: "01-recording", recording: "demo" },
  { file: "02-crash", recording: "demo", prepare: toCrash },
  { file: "03-answer", recording: "demo", prepare: toCause },
  {
    file: "04-breakpoint",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.locator(".cm-gutterElement", { hasText: /^48$/ }).click();
      await page.keyboard.press("Shift+F5");
      await title(page).filter({ hasText: "add()" }).waitFor();
    },
  },
  {
    file: "05-memory",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.keyboard.press("m");
      await page.getByRole("textbox", { name: texts["memory.address"], exact: true }).fill("0x10b778");
      await page.keyboard.press("Enter");
    },
  },
  {
    file: "06-internals",
    recording: "demo",
    prepare: async (page, texts) => {
      await toCrash(page, texts);
      await page.keyboard.press("i");
      await page.getByRole("heading", { name: texts["code.registers"] }).waitFor();
    },
  },
  {
    file: "07-no-debug-information",
    recording: "stripped",
    prepare: async (page, texts) => {
      await page.getByRole("button", { name: texts["about.toCrash"], exact: true }).click();
      await page.getByText(texts["symbols.title"]).waitFor();
      await ask(page, /./);
    },
  },
  { file: "08-damaged", recording: "damaged", prepare: async (page, texts) => page.getByText(texts["damage.title"]).waitFor() },
  { file: "09-phone", recording: "demo", phone: true, prepare: toCause },
];

async function take(browser: Browser, language: string, texts: Texts): Promise<void> {
  const folder = join(root, "docs/images", language);
  mkdirSync(folder, { recursive: true });
  for (const { file: name, recording, phone, prepare } of pictures) {
    const server = spawn(executable, ["serve", recordings[recording], "--source", sources], {
      stdio: ["ignore", "pipe", "ignore"],
      windowsHide: true,
    });
    const context = await browser.newContext({
      viewport: phone ? { width: 390, height: 844 } : { width: 1440, height: 900 },
      locale: language,
      deviceScaleFactor: phone ? 2 : 1,
    });
    try {
      const [address] = (await once(createInterface(server.stdout), "line")) as [string];
      const page = await context.newPage();
      await page.addInitScript((code) => {
        localStorage.setItem("hindsight.language", code);
      }, language);
      await page.goto(address);
      await title(page).waitFor();
      await prepare?.(page, texts);
      await page.waitForLoadState("networkidle");
      // The panels arrive after the title.
      await page.waitForTimeout(500);
      // A question on a narrow screen scrolls to its answer.
      await page.evaluate(() => {
        window.scrollTo(0, 0);
      });
      await page.screenshot({ path: join(folder, `${name}.png`) });
    } catch (error) {
      throw new Error(`${language}/${name}`, { cause: error });
    } finally {
      await context.close();
      server.kill();
    }
  }
}

const browser = await chromium.launch();
try {
  await Promise.all([take(browser, "en", en), take(browser, "tr", tr)]);
} finally {
  await browser.close();
}
