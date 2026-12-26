// Builds the archive for this system and the extension for the editor into
// target/package. Needs the built interface and the compiled C programs.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { notices } from "./notices.mjs";

const root = join(import.meta.dirname, "..");
const windows = process.platform === "win32";
if (process.arch !== "x64" || !["win32", "linux"].includes(process.platform)) {
  throw new Error("packages are made for Windows and Linux on x86-64 only");
}
const target = windows ? "x86_64-pc-windows-msvc" : "x86_64-unknown-linux-gnu";
const run = (program, given, cwd = root, more = {}) =>
  execFileSync(program, given, { cwd, stdio: "inherit", env: { ...process.env, ...more } });

const { packages } = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version=1", "--locked", "--no-deps"], { cwd: root, encoding: "utf8" }),
);
const { version } = packages.find(({ name }) => name === "hs-cli");
const manifest = JSON.parse(readFileSync(join(root, "editors", "vscode", "package.json"), "utf8"));
if (manifest.version !== version) throw new Error(`the extension has the version ${manifest.version}, not ${version}`);

const { text, count, without } = notices(target);
if (without.length > 0) throw new Error(`no licence text for ${without.join(", ")}`);

// Messages of the compiler name source files. Without the folders of this
// computer, and in a folder of its own because the options change everything.
const home = process.env.CARGO_HOME ?? join(homedir(), ".cargo");
const options = [`--remap-path-prefix=${home}=cargo`, `--remap-path-prefix=${root}=.`];
const built = join(root, "target", "package-build");
run("cargo", ["build", "--release", "--locked", "-p", "hs-cli", "--target-dir", built], root, {
  CARGO_ENCODED_RUSTFLAGS: options.join("\x1f"),
});

const output = join(root, "target", "package");
rmSync(output, { recursive: true, force: true });

/** Puts a folder into a zip file. Windows has a tar that can write them. */
function zip(folder, names, file) {
  if (windows) run(join(process.env.SystemRoot, "System32", "tar.exe"), ["-a", "-cf", `${file}.zip`, ...names], folder);
  else run("zip", ["-q", "-r", "-X", `${file}.zip`, ...names], folder);
}

const name = `hindsight-${version}-${target}`;
const folder = join(output, name);
mkdirSync(join(folder, "example"), { recursive: true });
const program = windows ? "hindsight.exe" : "hindsight";
copyFileSync(join(built, "release", program), join(folder, program));
copyFileSync(join(root, "LICENSE"), join(folder, "LICENSE"));
copyFileSync(join(root, "scripts", "notices", "README.txt"), join(folder, "README.txt"));
copyFileSync(join(root, "guests", "c", "ledger.c"), join(folder, "example", "ledger.c"));
copyFileSync(join(root, "guests", "c", "build", "O0", "ledger.wasm"), join(folder, "example", "ledger.wasm"));
writeFileSync(join(folder, "THIRD-PARTY-NOTICES.txt"), text);
if (windows) zip(output, [name], name);
else run("tar", ["-czf", `${name}.tar.gz`, name], output);

// An extension package is a zip file with two lists of its content.
const extension = join(output, "vsix");
mkdirSync(join(extension, "extension"), { recursive: true });
for (const file of ["package.json", "extension.js", "README.md"]) {
  cpSync(join(root, "editors", "vscode", file), join(extension, "extension", file));
}
copyFileSync(join(root, "LICENSE"), join(extension, "extension", "LICENSE"));
writeFileSync(
  join(extension, "[Content_Types].xml"),
  `<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="json" ContentType="application/json"/>
  <Default Extension="js" ContentType="application/javascript"/>
  <Default Extension="md" ContentType="text/markdown"/>
  <Default Extension="vsixmanifest" ContentType="text/xml"/>
  <Override PartName="/extension/LICENSE" ContentType="text/plain"/>
</Types>
`,
);
writeFileSync(
  join(extension, "extension.vsixmanifest"),
  `<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="${manifest.name}" Version="${version}" Publisher="${manifest.publisher}"/>
    <DisplayName>${manifest.displayName}</DisplayName>
    <Description xml:space="preserve">${manifest.description}</Description>
    <Categories>${manifest.categories.join(",")}</Categories>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="${manifest.engines.vscode}"/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace"/>
    </Properties>
    <License>extension/LICENSE</License>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code"/>
  </Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/>
  </Assets>
</PackageManifest>
`,
);
zip(extension, ["extension.vsixmanifest", "[Content_Types].xml", "extension"], "package");
const vsix = `hindsight-vscode-${version}.vsix`;
copyFileSync(join(extension, "package.zip"), join(output, vsix));
rmSync(extension, { recursive: true });

console.log(`${String(count)} packages of other authors`);
for (const file of [`${name}.${windows ? "zip" : "tar.gz"}`, vsix]) {
  const bytes = readFileSync(join(output, file));
  console.log(`${createHash("sha256").update(bytes).digest("hex")}  ${file}  ${(bytes.length / 1e6).toFixed(1)} MB`);
}
