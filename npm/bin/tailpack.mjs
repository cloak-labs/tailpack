#!/usr/bin/env node
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { spawnSync } from "node:child_process";

const target = `${process.platform}-${process.arch}`;
const supported = new Set(["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64", "win32-x64"]);
if (!supported.has(target)) {
  console.error(`Tailpack does not provide a binary for ${target}. Build from source instead.`);
  process.exit(1);
}
if (process.platform === "linux" && !process.report.getReport().header.glibcVersionRuntime) {
  console.error(
    "The Tailpack Linux binary requires glibc. Build Tailpack from source on musl Linux.",
  );
  process.exit(1);
}
const name = `@crosswindcss/tailpack-${target}`;
const require = createRequire(import.meta.url);
const { version } = require("../package.json");
let manifest;
try {
  manifest = require.resolve(`${name}/package.json`);
} catch {
  console.error(
    `Missing ${name}@${version}. Reinstall with optional dependencies enabled (npm install --include=optional), or build Tailpack from source.`,
  );
  process.exit(1);
}
const installed = require(manifest);
if (installed.name !== name || installed.version !== version) {
  console.error(
    `Expected ${name}@${version}, found ${installed.name}@${installed.version}. Reinstall Tailpack with optional dependencies enabled.`,
  );
  process.exit(1);
}
const binary = join(
  dirname(manifest),
  "bin",
  process.platform === "win32" ? "tailpack.exe" : "tailpack",
);
const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`Could not run the Tailpack binary for ${target}: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) {
  process.kill(process.pid, result.signal);
} else {
  process.exit(result.status ?? 1);
}
