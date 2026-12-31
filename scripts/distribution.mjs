import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { isDeepStrictEqual } from "node:util";

export const targets = ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64", "win32-x64"];
export const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

// setup-node puts npm.cmd beside node.exe. Run its JS entry without invoking a shell.
export function npm(args, cwd, env = process.env) {
  const windows = process.platform === "win32";
  return execFileSync(
    windows ? process.execPath : "npm",
    windows ? [join(dirname(process.execPath), "node_modules/npm/bin/npm-cli.js"), ...args] : args,
    { cwd, env, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] },
  );
}

export async function readWrapper(crate) {
  const wrapper = JSON.parse(await readFile(join(crate, "npm/package.json"), "utf8"));
  const cargo = await readFile(join(crate, "Cargo.toml"), "utf8");
  const version = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (wrapper.name !== "@crosswindcss/tailpack" || !version || wrapper.version !== version)
    throw new Error("Tailpack npm and crate versions must match");
  const names = Object.keys(wrapper.optionalDependencies ?? {});
  if (
    !names.length ||
    names.some(
      (name) =>
        !targets.some((target) => name === `${wrapper.name}-${target}`) ||
        wrapper.optionalDependencies[name] !== version,
    )
  )
    throw new Error("Invalid Tailpack platform package declaration");
  return wrapper;
}

// Both pack and verify derive the allowed source archives from the same reviewed inputs.
export async function nativeInputs(crate) {
  const thirdParty = join(crate, "third-party");
  const manifest = JSON.parse(await readFile(join(thirdParty, "manifest.json"), "utf8"));
  const lock = await readFile(join(crate, "Cargo.lock"));
  const notice = await readFile(join(thirdParty, "THIRD_PARTY_NOTICES.txt"));
  if (
    manifest.format !== 2 ||
    sha256(lock) !== manifest.cargoLockSha256 ||
    sha256(notice) !== manifest.noticeSha256 ||
    !Array.isArray(manifest.packages) ||
    !manifest.sources ||
    typeof manifest.sources !== "object"
  )
    throw new Error("Tailpack third-party notices must match the reviewed lockfile and manifest");
  const files = new Map([
    ["LICENSE", join(crate, "LICENSE")],
    ["THIRD_PARTY_NOTICES.txt", join(thirdParty, "THIRD_PARTY_NOTICES.txt")],
  ]);
  const mpl = manifest.packages.filter((pkg) => /MPL-2\.0/.test(pkg.declaredLicense));
  if (Object.keys(manifest.sources).length !== mpl.length)
    throw new Error("Source archive inventory differs from the MPL dependencies");
  const extractorLicense = await readFile(join(crate, "vendor/tailwindcss/LICENSE"));
  if (
    sha256(extractorLicense) !== manifest.extractor?.licenseSha256 ||
    !notice.includes(extractorLicense.toString().trimEnd())
  )
    throw new Error("Missing Tailwind extractor license in the native distribution");
  const deps = lock.toString("utf8").split("[[package]]");
  for (const pkg of mpl) {
    const filename = `${pkg.name}-${pkg.version}.crate`;
    if (!/^[A-Za-z0-9_-]+-[0-9A-Za-z.+_-]+\.crate$/.test(filename))
      throw new Error("Invalid third-party source filename");
    const entry = deps.find(
      (block) =>
        block.includes(`\nname = "${pkg.name}"\n`) &&
        block.includes(`\nversion = "${pkg.version}"\n`),
    );
    const checksum = entry?.match(/^checksum = "([a-f0-9]{64})"$/m)?.[1];
    const source = join(thirdParty, filename);
    if (
      !checksum ||
      checksum !== manifest.sources[filename] ||
      sha256(await readFile(source)) !== checksum
    )
      throw new Error("Third-party source does not match Cargo.lock");
    files.set(`third-party-sources/${filename}`, source);
  }
  return files;
}

export function npmArchive(file, names) {
  const contents = execFileSync("tar", ["-tzf", file], { encoding: "utf8" })
    .trim()
    .split(/\r?\n/)
    .sort();
  if (!isDeepStrictEqual(contents, names.map((name) => `package/${name}`).sort()))
    throw new Error(`Unexpected package contents in ${file}`);
  return (name) =>
    execFileSync("tar", ["-xOf", file, `package/${name}`], { maxBuffer: 32 * 1024 * 1024 });
}

export async function checkWrapperArchive(crate, directory, wrapper) {
  if (Object.keys(wrapper.optionalDependencies).length !== targets.length)
    throw new Error("Tailpack must declare all supported platform packages");
  const files = ["LICENSE", "README.md", "bin/tailpack.mjs", "schema/tailpack.v1.json"];
  const extract = npmArchive(join(directory, `crosswindcss-tailpack-${wrapper.version}.tgz`), [
    ...files,
    "package.json",
  ]);
  const metadata = JSON.parse(extract("package.json"));
  if (
    !isDeepStrictEqual(metadata, wrapper) ||
    metadata.license !== "Apache-2.0" ||
    metadata.bin?.tailpack !== "bin/tailpack.mjs"
  )
    throw new Error("Tailpack wrapper metadata does not match the source");
  for (const name of files) {
    if (!extract(name).equals(await readFile(join(crate, "npm", name))))
      throw new Error(`Tailpack wrapper file changed: ${name}`);
  }
  if (!extract("LICENSE").equals(await readFile(join(crate, "LICENSE"))))
    throw new Error("Tailpack wrapper license mismatch");
}

export async function nativePackages(crate, directory, wrapper, commit) {
  const inputs = await nativeInputs(crate);
  const packages = [];
  for (const [name, version] of Object.entries(wrapper.optionalDependencies)) {
    const [os, cpu] = name.slice(wrapper.name.length + 1).split("-");
    const filename = `${name.replace(/^@/, "").replace("/", "-")}-${version}.tgz`;
    const binary = os === "win32" ? "bin/tailpack.exe" : "bin/tailpack";
    const extract = npmArchive(join(directory, filename), [
      ...inputs.keys(),
      binary,
      "package.json",
    ]);
    const pkg = JSON.parse(extract("package.json"));
    if (
      pkg.name !== name ||
      pkg.version !== version ||
      pkg.license !== "Apache-2.0" ||
      pkg.repository?.url !== wrapper.repository.url ||
      pkg.publishConfig?.access !== "public" ||
      !isDeepStrictEqual(pkg.os, [os]) ||
      !isDeepStrictEqual(pkg.cpu, [cpu]) ||
      !isDeepStrictEqual(pkg.libc, os === "linux" ? ["glibc"] : undefined) ||
      pkg.scripts ||
      pkg.dependencies ||
      pkg.optionalDependencies ||
      pkg.bin
    )
      throw new Error(`Invalid platform package: ${filename}`);
    if (pkg.tailpack?.commit !== commit)
      throw new Error(`Platform package built from a different revision: ${filename}`);
    if (pkg.tailpack.binarySha256 !== sha256(extract(binary)))
      throw new Error(`Platform executable checksum mismatch: ${filename}`);
    for (const [destination, source] of inputs) {
      if (!extract(destination).equals(await readFile(source)))
        throw new Error(`Platform package file mismatch: ${filename}/${destination}`);
    }
    packages.push({ name, version, filename, dependencies: [] });
  }
  return packages;
}
