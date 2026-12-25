// Fails if a comparison runtime is a dependency of the shipped executable.
import { execFileSync } from "node:child_process";
import { join } from "node:path";

const forbidden = /^(wasmtime|wasmi|cranelift|wasm-smith)/;
const tree = execFileSync(
  "cargo",
  ["tree", "--locked", "-p", "hs-cli", "--edges", "normal,build", "--prefix", "none", "--target", "all"],
  { cwd: join(import.meta.dirname, "..", ".."), encoding: "utf8" },
);
const names = new Set(tree.split("\n").map((line) => line.split(" ")[0] ?? ""));
if (!names.has("hs-server")) throw new Error("the dependency tree could not be read");
const found = [...names].filter((name) => forbidden.test(name));
if (found.length > 0) {
  console.error(`must not be shipped: ${found.join(", ")}`);
  process.exitCode = 1;
} else {
  console.log(`${String(names.size)} shipped packages, no comparison runtime`);
}
