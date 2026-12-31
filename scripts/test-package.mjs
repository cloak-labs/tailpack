#!/usr/bin/env node
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cp, mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { checkWrapperArchive, npm, readWrapper } from "./distribution.mjs";

const { values } = parseArgs({
  options: { "native-dir": { type: "string" }, published: { type: "boolean" } },
});
if (Boolean(values["native-dir"]) === Boolean(values.published))
  throw new Error("Pass --native-dir <directory with the platform archive> or --published");
const crate = fileURLToPath(new URL("../", import.meta.url));
const wrapper = await readWrapper(crate);
const target = `${process.platform}-${process.arch}`;
const folder = await mkdtemp(join(tmpdir(), "tailpack consumer "));
const env = {
  ...process.env,
  NODE_PATH: "",
  npm_config_cache: join(folder, "fresh-cache"),
  npm_config_offline: "true",
};
const run = (exe, args, cwd = folder) =>
  execFileSync(exe, args, {
    cwd,
    env,
    encoding: "utf8",
    stdio: "pipe",
    timeout: 30000,
  });
try {
  await writeFile(
    join(folder, "package.json"),
    JSON.stringify({ name: "consumer", private: true }),
  );
  const install = ["install", "--no-audit", "--no-fund", "--ignore-scripts", "--include=optional"];
  if (values.published) {
    npm(
      [...install, "--registry=https://registry.npmjs.org/", `${wrapper.name}@${wrapper.version}`],
      folder,
      { ...env, npm_config_offline: "false" },
    );
  } else {
    npm(["pack", "--ignore-scripts", "--pack-destination", folder], join(crate, "npm"), env);
    await checkWrapperArchive(crate, folder, wrapper);
    const archive = join(folder, `crosswindcss-tailpack-${wrapper.version}.tgz`);
    const native = resolve(
      values["native-dir"],
      `crosswindcss-tailpack-${target}-${wrapper.version}.tgz`,
    );
    npm([...install, "--offline", archive, native], folder, env);
  }
  const modules = join(folder, "node_modules/@crosswindcss");
  const cli = join(modules, "tailpack/bin/tailpack.mjs");
  const installed = join(modules, `tailpack-${target}`);
  const binary = join(installed, "bin", process.platform === "win32" ? "tailpack.exe" : "tailpack");
  const expected = `tailpack ${wrapper.version}`;
  assert.equal(run(binary, ["--version"]).trim(), expected);
  assert.equal(
    npm(["exec", "--offline", "--", "tailpack", "--version"], folder, env).trim(),
    expected,
  );
  const schema = JSON.parse(
    await readFile(join(modules, "tailpack/schema/tailpack.v1.json"), "utf8"),
  );
  assert.ok(schema.properties?.entries);
  const demo = run(binary, ["demo", "--json"]);
  assert.equal(JSON.parse(demo).selected_without_sources, true);
  assert.equal(run(process.execPath, [cli, "demo", "--json"]), demo);

  const app = join(folder, "test library");
  run(process.execPath, [cli, "demo", "--output", app]);
  const explain = run(
    process.execPath,
    [cli, "explain", "hover:bg-blue-700", "--entry", "hero"],
    app,
  );
  assert.match(explain, /hover:bg-blue-700/);
  assert.match(explain, /primitives\.tsx/);
  const catalog = run(process.execPath, [cli, "build", "--strict"], app);
  assert.equal(catalog, await readFile(join(app, "catalog.json"), "utf8"));
  run(binary, ["build", "--strict", "--output", "catalog.json"], app);
  assert.equal(catalog, await readFile(join(app, "catalog.json"), "utf8"));
  await rename(join(app, "src"), join(folder, "hidden sources"));
  const selected = run(
    process.execPath,
    [cli, "select", "--catalog", "catalog.json", "--entry", "shell", "--entry", "hero"],
    app,
  );
  assert.equal(selected, await readFile(join(app, "used.txt"), "utf8"));
  assert.match(selected, /hover:bg-blue-700/);
  assert.doesNotMatch(selected, /backdrop:blur-3xl|cursor-pointer/);

  // Pack the documented UI kit, then consume only its installed package.
  const library = join(folder, "library");
  const kit = join(library, "kit");
  const consumer = join(library, "app");
  for (const path of [
    "kit/package.json",
    "kit/components.js",
    "kit/index.js",
    "kit/tailpack.json",
    "app/package.json",
    "app/build.js",
  ])
    await cp(join(crate, "examples/library", path), join(library, path));
  const tools = { ...env, PATH: `${join(installed, "bin")}${delimiter}${env.PATH}` };
  npm(["pack", "--offline", "--ignore-scripts=false"], kit, tools);
  npm(
    [...install, "--offline", "--no-save", "--no-package-lock", join(kit, "example-ui-1.0.0.tgz")],
    consumer,
    tools,
  );
  await rename(kit, join(folder, "hidden kit"));
  npm(["run", "build"], consumer, tools);
  assert.match(await readFile(join(consumer, "used.txt"), "utf8"), /cursor-not-allowed/);
  await rename(installed, join(folder, "missing platform"));
  assert.throws(
    () => run(process.execPath, [cli, "--version"]),
    /Missing @crosswindcss\/tailpack-.*--include=optional/,
  );
  console.log(
    `${expected} checked the native executable, npm CLI, schema, UI kit and source-free selection on ${target}.`,
  );
} finally {
  await rm(folder, { recursive: true, force: true });
}
