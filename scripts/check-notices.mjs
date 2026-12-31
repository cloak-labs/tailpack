// Check all five shipped executables, including target-specific build dependencies.
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { nativeInputs } from "./distribution.mjs";

const root = join(import.meta.dirname, "..");
const targets = [
  "aarch64-apple-darwin",
  "x86_64-apple-darwin",
  "aarch64-unknown-linux-gnu",
  "x86_64-unknown-linux-gnu",
  "x86_64-pc-windows-msvc",
];
await nativeInputs(root);
const { packages } = JSON.parse(await readFile(join(root, "third-party/manifest.json"), "utf8"));
const expected = new Set();
for (const target of targets) {
  const tree = execFileSync(
    "cargo",
    ["tree", "--locked", "--prefix", "none", "-e", "normal,build", "--target", target],
    { cwd: root, encoding: "utf8" },
  );
  for (const row of tree.trim().split(/\r?\n/)) {
    const [name, version] = row.split(" ");
    if (!version?.startsWith("v")) throw new Error("Unexpected cargo tree entry " + row);
    expected.add(name + " " + version.slice(1));
  }
}
for (const pkg of packages) {
  const name = pkg.name + " " + pkg.version;
  if (!expected.delete(name)) throw new Error("Stale or duplicate notice for " + name);
  if (!pkg.licenseTexts?.length) throw new Error("Missing license text for " + name);
}
if (expected.size) throw new Error("Missing dependency notices for " + [...expected].join(", "));
console.log("Checked " + packages.length + " package notices and the vendored extractor license.");
