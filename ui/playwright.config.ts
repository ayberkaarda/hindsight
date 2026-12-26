import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  // A question replays hundreds of millions of instructions. The executable of
  // the tests is not optimised, and the computers of CI need five seconds for it.
  expect: { timeout: 20_000 },
  testDir: "e2e",
  globalSetup: "./e2e/setup.ts",
  forbidOnly: Boolean(process.env["CI"]),
  reporter: "line",
  use: { trace: "retain-on-failure" },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } } }],
});
