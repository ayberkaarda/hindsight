// Downloads the pinned C compiler for WebAssembly into target/wasi-sdk-<version>.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createWriteStream, existsSync, mkdirSync, renameSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { Readable, Transform } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const VERSION = "35.0";
const HASHES = {
  "x86_64-linux": "92848e3c1e3ba924d88489232ab916af7e7ff143ae9dd5f0e437ee0ba4e88d72",
  "x86_64-windows": "1b7b1a913800d15a033e70ec0d2ea5809023e683e08d0d57fd88c752545935ab",
  "arm64-linux": "9f80f1cf1a9fcbcd205a9ac1f0a73b3e979b1f21a91838969429a4fd6401c76d",
  "arm64-macos": "257b6c4cf1fa06006418c59e7c53a5ccf7d7020a8f18698ddef5550c17db3109",
  "x86_64-macos": "6499bc021cfe4d9130505ea54e3fa2334c994db8839051fb400eefbbe55f3b52",
};

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

/** The folder of the compiler. Downloads it if it is missing. */
export async function wasiSdk() {
  const folder = join(root, "target", `wasi-sdk-${VERSION}`);
  if (existsSync(join(folder, "bin"))) return folder;
  const systems = { win32: "windows", linux: "linux", darwin: "macos" };
  const processors = { x64: "x86_64", arm64: "arm64" };
  const system = `${processors[process.arch]}-${systems[process.platform]}`;
  const expected = HASHES[system];
  if (expected === undefined) throw new Error(`there is no pinned compiler for ${system}`);

  const name = `wasi-sdk-${VERSION}-${system}`;
  const url = `https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-35/${name}.tar.gz`;
  const parts = `${folder}.part`;
  rmSync(parts, { recursive: true, force: true });
  mkdirSync(parts, { recursive: true });
  console.log(`downloading ${url}`);
  const response = await fetch(url);
  if (!response.ok || response.body === null) throw new Error(`${url}: ${String(response.status)}`);
  const hash = createHash("sha256");
  const hashed = new Transform({
    transform(chunk, _encoding, done) {
      hash.update(chunk);
      done(null, chunk);
    },
  });
  const archive = join(parts, "sdk.tar.gz");
  await pipeline(Readable.fromWeb(response.body), hashed, createWriteStream(archive));
  const found = hash.digest("hex");
  if (found !== expected) throw new Error(`${name} has the hash ${found}, expected ${expected}`);
  // Relative names, because GNU tar takes the colon of a drive for a host.
  execFileSync("tar", ["-xzf", "sdk.tar.gz"], { cwd: parts, stdio: "inherit" });
  renameSync(join(parts, name), folder);
  rmSync(parts, { recursive: true, force: true });
  return folder;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) console.log(await wasiSdk());
