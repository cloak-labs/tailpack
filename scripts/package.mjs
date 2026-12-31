#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { chmod, cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { nativeInputs, npm, readWrapper, sha256, targets } from "./distribution.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const crate = root;
const { values } = parseArgs({
  options: { target: { type: "string" }, binary: { type: "string" }, output: { type: "string" } },
});
if (!targets.includes(values.target) || !values.binary || !values.output)
  throw new Error("Use --target <platform-arch> --binary <compiled-file> --output <directory>");
const wrapper = await readWrapper(crate);
const inputs = await nativeInputs(crate);
const [os, cpu] = values.target.split("-");
const name = `@crosswindcss/tailpack-${values.target}`;
if (wrapper.optionalDependencies[name] !== wrapper.version)
  throw new Error("Platform dependency version must match");
const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
const commit = git("rev-parse", "--verify", "HEAD");
if (git("status", "--porcelain", "--untracked-files=no"))
  throw new Error(
    "The Tailpack source tree has uncommitted changes. Build the release from a clean revision.",
  );

const directory = await mkdtemp(join(tmpdir(), "tailpack-package-"));
try {
  await mkdir(join(directory, "bin"));
  const packagedBinary = join(directory, "bin", os === "win32" ? "tailpack.exe" : "tailpack");
  await cp(resolve(values.binary), packagedBinary);
  await chmod(packagedBinary, 0o755);
  for (const [dest, source] of inputs) await cp(source, join(directory, dest));
  const metadata = {
    name,
    version: wrapper.version,
    license: "Apache-2.0",
    description: `Native Tailpack executable for ${values.target}. Install ${wrapper.name} for the CLI.`,
    repository: { type: "git", url: wrapper.repository.url },
    homepage: wrapper.homepage,
    bugs: wrapper.bugs,
    publishConfig: { access: "public" },
    os: [os],
    cpu: [cpu],
    ...(os === "linux" ? { libc: ["glibc"] } : {}),
    tailpack: { commit, binarySha256: sha256(await readFile(packagedBinary)) },
    files: ["bin", "LICENSE", "THIRD_PARTY_NOTICES.txt", "third-party-sources"],
  };
  await writeFile(join(directory, "package.json"), JSON.stringify(metadata, null, 2));
  await mkdir(resolve(values.output), { recursive: true });
  process.stdout.write(
    npm(["pack", "--ignore-scripts", "--pack-destination", resolve(values.output)], directory),
  );
} finally {
  await rm(directory, { recursive: true, force: true });
}
