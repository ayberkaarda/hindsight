// Compiles guests/c with the pinned compiler into guests/c/build, without and
// with optimisation. Nothing happens if the sources have not changed.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { wasiSdk } from "./fetch-wasi-sdk.mjs";

const folder = join(import.meta.dirname, "..", "guests", "c");
const build = join(folder, "build");
const sources = readdirSync(folder).filter((name) => name.endsWith(".c")).sort();

const hash = createHash("sha256");
for (const name of ["../../scripts/build-c-guests.mjs", "../../scripts/fetch-wasi-sdk.mjs", ...sources, "other/corners.c"]) {
  // Git can check the files out with other line ends.
  hash.update(name).update(readFileSync(join(folder, name), "utf8").replaceAll("\r\n", "\n"));
}
const expected = hash.digest("hex");
const stamp = join(build, "stamp");
if (existsSync(stamp) && readFileSync(stamp, "utf8") === expected) {
  console.log("the C programs are up to date");
} else {
  const sdk = await wasiSdk();
  rmSync(build, { recursive: true, force: true });
  for (const level of ["O0", "O2"]) {
    mkdirSync(join(build, level), { recursive: true });
    for (const name of sources) {
      // Programs without the C library
      const library = name === "last.c" ? ["-nostdlib"] : [];
      const output = join("build", level, name.replace(/\.c$/, ".wasm"));
      const options = ["--target=wasm32-wasip1", `-${level}`, "-g", "-Wall", "-Wextra", "-Werror"];
      // Without the folder of this computer in the file
      const paths = ["-ffile-prefix-map=" + folder + "=.", "-fdebug-compilation-dir=."];
      execFileSync(join(sdk, "bin", "clang"), [...options, ...library, ...paths, name, "-o", output], {
        cwd: folder,
        stdio: "inherit",
      });
    }
  }
  writeFileSync(stamp, expected);
  console.log(`compiled ${String(sources.length)} C programs`);
}
