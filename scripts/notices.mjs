// Collects the licences of everything that is in the packages.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dirname, "..");
const licence = /^(licen[cs]e|copying|copyright|notice|unlicense|ofl)/i;

const read = (path) => readFileSync(path, "utf8").replaceAll("\r\n", "\n").trim();

/** The licence texts in a folder. */
const texts = (folder) =>
  readdirSync(folder, { withFileTypes: true })
    .filter((entry) => entry.isFile() && licence.test(entry.name))
    .map((entry) => read(join(folder, entry.name)))
    .filter((text) => text.length > 0);

/** Texts that are not where they are expected. */
function missing(name, folder) {
  if (name === "zstd-sys") return texts(join(folder, "zstd"));
  const known = { "iced-x86": "iced-x86.txt", "ts-rs": "ts-rs.txt", "ts-rs-macros": "ts-rs.txt" };
  return known[name] ? [read(join(root, "scripts", "notices", known[name]))] : [];
}

/** The Rust packages that are linked into the executable. */
function crates(target) {
  const metadata = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version=1", "--locked", `--filter-platform=${target}`], {
      cwd: root,
      encoding: "utf8",
      maxBuffer: 1 << 28,
    }),
  );
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const own = new Set(metadata.workspace_members);
  const seen = new Set([metadata.packages.find((found) => found.name === "hs-cli").id]);
  // A set also visits what is added while it is walked through.
  for (const id of seen) {
    for (const { pkg, dep_kinds } of nodes.get(id).deps) {
      if (dep_kinds.some(({ kind }) => kind === null)) seen.add(pkg);
    }
  }
  return metadata.packages
    .filter((found) => seen.has(found.id) && !own.has(found.id))
    .map((found) => ({
      name: found.name,
      version: found.version,
      licence: found.license ?? "see the text",
      source: found.repository ?? `https://crates.io/crates/${found.name}`,
      texts: [...texts(dirname(found.manifest_path)), ...missing(found.name, dirname(found.manifest_path))],
    }));
}

/** The packages in the web interface. */
function scripts() {
  const found = new Map();
  /** Packages are found from the folder of the one that needs them. */
  const add = (name, from) => {
    let folder = from;
    while (!existsSync(join(folder, "node_modules", name, "package.json"))) {
      if (dirname(folder) === folder) throw new Error(`${name} is not installed`);
      folder = dirname(folder);
    }
    folder = realpathSync(join(folder, "node_modules", name));
    const manifest = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
    const key = `${name} ${manifest.version}`;
    if (found.has(key)) return;
    found.set(key, {
      name,
      version: manifest.version,
      licence: manifest.license ?? "see the text",
      source: (manifest.repository?.url ?? manifest.repository ?? `https://www.npmjs.com/package/${name}`).replace(/^git\+/, ""),
      texts: texts(folder),
    });
    for (const needed of Object.keys(manifest.dependencies ?? {})) add(needed, folder);
  };
  const ui = join(root, "ui");
  const { dependencies } = JSON.parse(readFileSync(join(ui, "package.json"), "utf8"));
  // Tailwind writes a part of the style sheet.
  for (const name of [...Object.keys(dependencies), "tailwindcss"]) add(name, ui);
  return [...found.values()];
}

/** The Rust library and the C library of the example. */
function others() {
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { cwd: root, encoding: "utf8" }).trim();
  const licences = join(sysroot, "share", "doc", "rust", "licenses");
  const version = execFileSync("rustc", ["--version"], { cwd: root, encoding: "utf8" }).split(" ")[1];
  return [
    {
      name: "Rust standard library",
      version,
      licence: "MIT OR Apache-2.0",
      source: "https://github.com/rust-lang/rust",
      texts: ["MIT.txt", "Apache-2.0.txt"].map((name) => read(join(licences, name))),
    },
    {
      name: "wasi-libc (in example/ledger.wasm)",
      version: "wasi-sdk-35",
      licence: "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT, and those of its parts",
      source: "https://github.com/WebAssembly/wasi-libc",
      texts: [read(join(root, "scripts", "notices", "wasi-libc.txt"))],
    },
  ];
}

/** The text of the file, and the packages that come without a licence text. */
export function notices(target) {
  const packages = [...crates(target), ...scripts(), ...others()].sort((a, b) => (a.name < b.name ? -1 : 1));
  const users = new Map();
  for (const { name, version, texts } of packages) {
    for (const text of texts) users.set(text, [...(users.get(text) ?? []), `${name} ${version}`]);
  }
  const line = "=".repeat(78);
  const text = [
    "Hindsight contains the following software of other authors. None of it was changed.",
    "",
    ...packages.map(({ name, version, licence, source }) => `${name} ${version}\n  Licence: ${licence}\n  Source:  ${source}`),
    "",
    ...[...users].map(([text, names]) => `${line}\nUsed by: ${names.join(", ")}\n\n${text}\n`),
  ].join("\n");
  return { text, count: packages.length, without: packages.filter(({ texts }) => texts.length === 0).map(({ name }) => name) };
}
