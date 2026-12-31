// Only the npm archives can be published. Preserve the verified order and digests.
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { readFile, readdir, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { checkWrapperArchive, nativePackages, npm, readWrapper, sha256 } from "./distribution.mjs";

const { values } = parseArgs({
  options: { prepare: { type: "boolean" }, directory: { type: "string" } },
});
const root = resolve(import.meta.dirname, "..");
const dir = resolve(values.directory || "artifacts");
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
const commit = git("rev-parse", "HEAD");
assert.equal(
  git("status", "--porcelain", "--untracked-files=no"),
  "",
  "Commit changes before review",
);
const wrapper = await readWrapper(root);
const native = await nativePackages(root, dir, wrapper, commit);
if (values.prepare) {
  npm(["pack", "--pack-destination", dir, "--ignore-scripts"], join(root, "npm"));
}
await checkWrapperArchive(root, dir, wrapper);
const files = [];
const last = { ...wrapper, filename: `crosswindcss-tailpack-${wrapper.version}.tgz` };
for (const { name, version, filename } of [...native, last]) {
  const data = await readFile(join(dir, filename));
  files.push({ name, version, filename, sha256: sha256(data) });
}
const manifest = { commit, files };
const file = join(dir, "manifest.json");
if (values.prepare) await writeFile(file, JSON.stringify(manifest, null, 2) + "\n", { flag: "wx" });
assert.deepEqual(JSON.parse(await readFile(file, "utf8")), manifest);
assert.deepEqual(
  (await readdir(dir)).sort(),
  ["manifest.json", ...files.map((f) => f.filename)].sort(),
);
console.log(`Verified ${files.length} archives at ${commit}`);
console.log(sha256(await readFile(file)), " manifest.json");
