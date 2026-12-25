import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { executable, recordings, root } from "./recordings.ts";

/** Removes the names and the debug information from a module. */
function strip(module: Buffer): Buffer {
  const kept = [module.subarray(0, 8)];
  for (let at = 8; at < module.length; ) {
    const start = at;
    const id = module.readUInt8(at);
    let size = 0;
    let byte: number;
    let shift = 1;
    do {
      at += 1;
      byte = module.readUInt8(at);
      size += (byte & 127) * shift;
      shift *= 128;
    } while (byte & 128);
    at += 1 + size;
    if (id !== 0) kept.push(module.subarray(start, at));
  }
  return Buffer.concat(kept);
}

function record(output: string, ...program: string[]): void {
  execFileSync(executable, ["record", "--force", "--output", output, ...program], { stdio: "ignore", windowsHide: true });
}

/** Makes the recordings that the tests open. */
export default function setup(): void {
  if (!existsSync(recordings.demo)) {
    execFileSync(process.execPath, [join(root, "scripts/demo.mjs")], {
      env: { ...process.env, HINDSIGHT: executable },
      stdio: ["ignore", "ignore", "inherit"],
      windowsHide: true,
    });
  }
  const folder = join(root, "target/e2e");
  const texts = join(folder, "texts");
  mkdirSync(texts, { recursive: true });

  const demo = readFileSync(recordings.demo);
  writeFileSync(recordings.damaged, demo.subarray(0, Math.floor(demo.length * 0.7)));
  const newer = Buffer.from(demo);
  newer.writeUInt32LE(newer.readUInt32LE(8) + 1, 8);
  writeFileSync(recordings.newer, newer);

  record(recordings.ended, join(root, "guests/c/build/O0/corners.wasm"));

  const module = join(folder, "stripped.wasm");
  writeFileSync(module, strip(readFileSync(join(root, "guests/c/build/O0/wordcount.wasm"))));
  // The long word damages the link to the word before it, which then leads into another word.
  writeFileSync(
    join(texts, "short.txt"),
    "meadow harbour lantern thistle copper willow saddle pebble ribbon kettle feather anchor button candle ladder marble needle orchard pepper quarry domus counterclockwise domus ",
  );
  record(recordings.stripped, "--dir", `${texts}::.`, module, "short.txt");
}
