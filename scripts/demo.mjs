// Makes the example of the README: seven invented texts and a recording of
// guests/c/wordcount.c, which counts their words and crashes. The files are
// the same on every computer.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const folder = join(root, "target", "demo");
const texts = join(folder, "texts");
const recording = join(folder, "wordcount.hsr");

// The program keeps both words in one list. The long one is one letter longer
// than there is room for, so it damages the link to the early one.
const early = "domus";
const long = "counterclockwise";

let state = 0x2545f491;
/** @param {number} end */
function below(end) {
  state ^= state << 13;
  state ^= state >>> 17;
  state ^= state << 5;
  return (state >>> 0) % end;
}

const starts = ["b", "br", "c", "ch", "d", "f", "g", "gr", "h", "k", "l", "m", "n", "p", "pl", "r", "s", "st", "t", "tr", "v", "w"];
const vowels = ["a", "e", "i", "o", "u", "ea", "ou"];
const ends = ["", "", "n", "r", "s", "t", "l", "nd", "m"];
const syllable = () => [starts, vowels, ends].map((part) => part[below(part.length)]).join("");

function vocabulary(count) {
  const words = new Set();
  while (words.size < count) {
    const word = Array.from({ length: 1 + below(3) }, syllable).join("");
    // The program has room for 15 letters and the zero after them.
    if (word.length > 1 && word.length < 16 && word !== early) words.add(word);
  }
  return [...words];
}

function text(words, length) {
  const parts = [];
  for (let size = 0, column = 0; size < length; ) {
    // Few words are frequent, as in real texts.
    const word = words[Math.floor(words.length * (below(65536) / 65536) ** 4)];
    column += word.length + 1;
    const space = column > 72 ? "\n" : " ";
    if (space === "\n") column = 0;
    parts.push(word, space);
    size += word.length + 1;
  }
  return parts.join("");
}

if (!existsSync(recording) || process.argv.includes("--force")) {
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(texts, { recursive: true });
  const words = vocabulary(40_000);
  const names = [];
  for (let volume = 1; volume <= 7; volume += 1) {
    let content = text(words, 1_500_000);
    /** @type {(word: string, place: number) => void} */
    const insert = (word, place) => {
      const space = content.indexOf(" ", place);
      content = `${content.slice(0, space)} ${word}${content.slice(space)}`;
    };
    if (volume === 1) insert(early, 100_000);
    if (volume === 6) insert(long, 900_000);
    if (volume === 7) insert(early, 1_100_000);
    names.push(`vol${String(volume)}.txt`);
    writeFileSync(join(texts, `vol${String(volume)}.txt`), content);
  }
  const executable = process.env.HINDSIGHT ?? join(root, "target", "release", "hindsight");
  if (!process.env.HINDSIGHT) {
    execFileSync("cargo", ["build", "--release", "--locked", "-p", "hs-cli"], { cwd: root, stdio: "inherit" });
  }
  const result = spawnSync(
    executable,
    ["record", "--output", recording, "--dir", `${texts}::.`, join(root, "guests", "c", "build", "O0", "wordcount.wasm"), ...names],
    { stdio: ["ignore", "ignore", "inherit"] },
  );
  if (result.status !== 0) process.exit(result.status ?? 1);
}
console.log(recording);
