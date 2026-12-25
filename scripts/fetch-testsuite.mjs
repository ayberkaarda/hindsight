// Downloads the official WebAssembly test suite (Apache-2.0) into testsuite/.
// Git checks the content against the commit hash, so the hash is the checksum.
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const source = "https://github.com/WebAssembly/testsuite";
const versions = {
  // The last state before the features of WebAssembly 3.0 were mixed in.
  "2.0": "aa6e47bc53d0d1f606d14188a565edfd4a0c9f4a",
  "3.0": "8e2554a5363cfc97c12b99604cde12bd04c4e11c",
};

for (const [version, commit] of Object.entries(versions)) {
  const target = join(import.meta.dirname, "..", "testsuite", version);
  const git = (...args) =>
    execFileSync("git", ["-C", target, "-c", "core.autocrlf=false", ...args], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
  const current = () => {
    try {
      // Without the first check, git would answer for the surrounding repository.
      return git("rev-parse", "--git-dir") === ".git" ? git("rev-parse", "HEAD") : "";
    } catch {
      return "";
    }
  };
  mkdirSync(target, { recursive: true });
  if (current() !== commit) {
    git("init", "--quiet");
    git("fetch", "--quiet", "--depth", "1", source, commit);
    git("checkout", "--quiet", "--force", "FETCH_HEAD");
  }
  if (current() !== commit) throw new Error(`the test suite ${version} is not at the expected commit`);
  console.log(`test suite ${version} at ${commit}`);
}
