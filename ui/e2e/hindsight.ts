import { spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { AxeBuilder } from "@axe-core/playwright";
import { expect, test as base, type Locator, type Page } from "@playwright/test";
import { executable, recordings, sources } from "./recordings.ts";

async function firstLine(process: ChildProcess): Promise<string> {
  if (!process.stdout) throw new Error("no output from the server");
  for await (const line of createInterface(process.stdout)) return line;
  throw new Error("the server ended before it printed its address");
}

type Serve = (recording?: keyof typeof recordings, options?: { source?: boolean }) => Promise<string>;

interface Fixtures {
  /** Starts the real executable and gives its address. */
  serve: Serve;
  /** What the browser reports about the page. A test fails if there is anything. */
  problems: string[];
}

export const test = base.extend<Fixtures>({
  // Playwright requires the first argument to be a destructuring pattern.
  // eslint-disable-next-line no-empty-pattern
  serve: async ({}, use) => {
    const servers: { server: ChildProcess; ended: Promise<unknown> }[] = [];
    await use(async (recording, { source = true } = {}) => {
      const options = recording ? [recordings[recording], ...(source ? ["--source", sources] : [])] : [];
      const server = spawn(executable, ["serve", ...options], {
        stdio: ["ignore", "pipe", "ignore"],
        windowsHide: true,
      });
      servers.push({ server, ended: once(server, "exit") });
      return firstLine(server);
    });
    for (const { server, ended } of servers) {
      server.kill();
      await ended;
    }
  },
  problems: [
    async ({ page }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(error.message));
      page.on("console", (message) => {
        // The page explains an answer with an error code itself.
        const { url } = message.location();
        if (["error", "warning"].includes(message.type()) && !url.includes("/api/")) problems.push(message.text());
      });
      await use(problems);
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});

/** Goes from the first page to the crash and waits for all panels. */
export async function openCrash(page: Page, address: string): Promise<void> {
  await page.goto(address);
  await page.getByRole("button", { name: "Go to the crash" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Trap in find(), line 36: read outside memory");
}

export const title = (page: Page): Locator => page.getByRole("heading", { level: 1 });
export const tick = (page: Page): Locator => page.getByRole("textbox", { name: "Tick" });

export async function expectAccessible(page: Page): Promise<void> {
  const { violations } = await new AxeBuilder({ page }).analyze();
  const found = violations.map(({ id, nodes }) => `${id}: ${nodes.map(({ html }) => html.slice(0, 160)).join(" | ")}`);
  expect.soft(found).toEqual([]);
}

export { expect } from "@playwright/test";
