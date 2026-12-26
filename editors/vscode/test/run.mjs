// Starts a real editor with this extension and an example program. It opens a
// window; on a computer without a screen it needs a virtual one.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runTests } from "@vscode/test-electron";

const extension = join(import.meta.dirname, "..");
const root = join(extension, "..", "..");
const executable = join(root, "target", "debug", process.platform === "win32" ? "hindsight.exe" : "hindsight");
const guests = join(root, "guests", "c");
const folder = mkdtempSync(join(tmpdir(), "hindsight-editor-"));

try {
  const recording = join(folder, "ledger.hsr");
  execFileSync(executable, ["record", "--output", recording, join(guests, "build", "O0", "ledger.wasm")]);
  const settings = join(folder, "user", "User");
  mkdirSync(settings, { recursive: true });
  writeFileSync(join(settings, "settings.json"), JSON.stringify({ "hindsight.executable": executable }));
  await runTests({
    version: "1.151.1",
    extensionDevelopmentPath: extension,
    extensionTestsPath: join(import.meta.dirname, "steps.js"),
    extensionTestsEnv: { RECORDING: recording },
    launchArgs: [guests, "--disable-extensions", "--user-data-dir", join(folder, "user")],
  });
} finally {
  rmSync(folder, { recursive: true, force: true });
}
