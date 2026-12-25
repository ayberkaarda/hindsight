// Generates the TypeScript types from Rust. Without --write it only compares
// them with the committed files and fails on a difference.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = join(import.meta.dirname, "..", "..");
const committed = join(root, "ui", "src", "bindings");
const generated = mkdtempSync(join(tmpdir(), "hindsight-types-"));

/** @param {string} directory @returns {Map<string, string>} */
function read(directory) {
  if (!existsSync(directory)) return new Map();
  const names = readdirSync(directory, { recursive: true, encoding: "utf8" }).filter((name) => name.endsWith(".ts"));
  return new Map(
    names.sort().map((name) => [name, readFileSync(join(directory, name), "utf8").replaceAll("\r\n", "\n")]),
  );
}

try {
  execFileSync("cargo", ["test", "--workspace", "--locked", "--quiet", "export_bindings"], {
    cwd: root,
    env: { ...process.env, TS_RS_EXPORT_DIR: generated },
    stdio: ["ignore", "ignore", "inherit"],
  });
  const expected = read(generated);
  if (expected.size === 0) throw new Error("no types were generated");

  if (process.argv.includes("--write")) {
    rmSync(committed, { recursive: true, force: true });
    cpSync(generated, committed, { recursive: true });
    console.log(`wrote ${String(expected.size)} type files`);
  } else {
    const actual = read(committed);
    const names = new Set([...expected.keys(), ...actual.keys()]);
    const stale = [...names].filter((name) => expected.get(name) !== actual.get(name));
    if (stale.length > 0) {
      console.error(`stale types: ${stale.join(", ")}. Run "just types".`);
      process.exitCode = 1;
    } else {
      console.log(`${String(expected.size)} type files up to date`);
    }
  }
} finally {
  rmSync(generated, { recursive: true, force: true });
}
