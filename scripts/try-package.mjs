// Unpacks the archive in target/package into an empty folder and follows its
// README.txt from the crash to the planted bug.
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const windows = process.platform === "win32";
const packages = join(import.meta.dirname, "..", "target", "package");
const archive = readdirSync(packages).find((name) => name.endsWith(windows ? ".zip" : ".tar.gz"));
assert(archive, "there is no archive, run `just package` first");

const place = mkdtempSync(join(tmpdir(), "hindsight-package-"));
try {
  const tar = windows ? join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
  execFileSync(tar, ["-xf", join(packages, archive)], { cwd: place });
  const [name] = readdirSync(place);
  const folder = join(place, name);
  for (const file of ["LICENSE", "README.txt", "THIRD-PARTY-NOTICES.txt"]) assert(existsSync(join(folder, file)), file);

  const program = join(folder, windows ? "hindsight.exe" : "hindsight");
  const names = [homedir(), join(import.meta.dirname, "..")];
  for (const name of names) assert(!readFileSync(program).includes(name), "the program names a folder of this computer");
  const hindsight = (...given) => {
    const { status, stdout, stderr } = spawnSync(program, given, { cwd: folder, encoding: "utf8" });
    return { status, output: stdout + stderr };
  };
  assert(name.includes(hindsight("--version").output.trim().split(" ")[1]));
  assert.match(hindsight("record", "example/ledger.wasm").output, /The program failed: out of bounds memory access/);
  assert.match(hindsight("state", "ledger.hsr", "--variables").output, /largest_gap\s+ledger\.c:38/);
  const found = hindsight("find", "ledger.hsr", "--variable", "account->next").output;
  const line = Number(/set_label\s+ledger\.c:(\d+)/.exec(found)?.[1]);
  const source = readFileSync(join(folder, "example", "ledger.c"), "utf8").split("\n");
  assert.match(source[line - 1], /label\[i\] = text\[i\]/);

  // The interface is in the executable.
  const server = spawn(program, ["serve", "ledger.hsr", "--source", "example"], { cwd: folder });
  try {
    const address = await new Promise((resolve, reject) => {
      let output = "";
      const read = (part) => {
        output += part;
        const [found] = /http:\/\/\S+/.exec(output) ?? [];
        if (found) resolve(found);
      };
      server.stdout.on("data", read);
      server.stderr.on("data", read);
      server.on("exit", () => reject(new Error(`the server ended: ${output}`)));
      setTimeout(() => reject(new Error(`no address: ${output}`)), 30_000).unref();
    });
    const page = await fetch(address);
    assert.equal(page.status, 200);
    assert.match(await page.text(), /<title>Hindsight<\/title>/);
  } finally {
    const ended = new Promise((resolve) => server.on("exit", resolve));
    server.kill();
    await ended;
  }
  console.log(`${archive}: the example leads to line ${String(line)}, and the interface answers`);
} finally {
  rmSync(place, { recursive: true, force: true, maxRetries: 5 });
}
