import { join } from "node:path";

export const root = join(import.meta.dirname, "../..");
const file = process.platform === "win32" ? "hindsight.exe" : "hindsight";
export const executable = join(root, "target/debug", file);
export const sources = join(root, "guests/c");

export const recordings = {
  demo: join(root, "target/demo/wordcount.hsr"),
  /** Returns at its end, so no function runs there */
  ended: join(root, "target/e2e/ended.hsr"),
  /** Ends in the middle of a segment */
  damaged: join(root, "target/e2e/damaged.hsr"),
  /** Has a format version that does not exist yet */
  newer: join(root, "target/e2e/newer.hsr"),
  /** Has no names and no debug information */
  stripped: join(root, "target/e2e/stripped.hsr"),
};
