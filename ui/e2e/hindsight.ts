import { spawn, type ChildProcess } from "node:child_process";
import { once } from "node:events";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { test as base } from "@playwright/test";

const executable = join(
  import.meta.dirname,
  "../../target/debug",
  process.platform === "win32" ? "hindsight.exe" : "hindsight",
);

async function start(process: ChildProcess): Promise<string> {
  if (!process.stdout) throw new Error("no output from the server");
  for await (const line of createInterface(process.stdout)) return line;
  throw new Error("the server ended before it printed its address");
}

/** Starts the real executable and gives its address to the test. */
export const test = base.extend<{ address: string }>({
  // Playwright requires the first argument to be a destructuring pattern.
  // eslint-disable-next-line no-empty-pattern
  address: async ({}, use) => {
    const server = spawn(executable, ["serve"], { stdio: ["ignore", "pipe", "inherit"], windowsHide: true });
    const ended = once(server, "exit");
    try {
      await use(await start(server));
    } finally {
      server.kill();
      await ended;
    }
  },
});

export { expect } from "@playwright/test";
