// Exercise normal optional dependency resolution without publishing or using npm credentials.
import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { promisify } from "node:util";
import { readWrapper, sha256 } from "./distribution.mjs";

const dir = resolve(process.argv[2] || "artifacts");
const wrapper = await readWrapper(resolve(import.meta.dirname, ".."));
const platform = wrapper.name + "-" + process.platform + "-" + process.arch;
const { files } = JSON.parse(await readFile(join(dir, "manifest.json"), "utf8"));
const archives = new Map();
for (const { name, version, filename, sha256: digest } of files) {
  assert.equal(filename, name.replace(/^@/, "").replace("/", "-") + "-" + version + ".tgz");
  const path = join(dir, filename);
  const body = await readFile(path);
  assert.equal(sha256(body), digest);
  const metadata = JSON.parse(execFileSync("tar", ["-xOf", path, "package/package.json"]));
  assert.equal(metadata.name, name);
  assert.equal(metadata.version, wrapper.version);
  archives.set(name, { metadata, body, filename });
}
const downloads = new Set();
const server = createServer((req, res) => {
  const name = decodeURIComponent(req.url.slice(1)).split("/-/")[0];
  const item = archives.get(name);
  if (req.method !== "GET" || !item) return res.writeHead(404).end();
  const { metadata, body, filename } = item;
  const path = "/" + name + "/-/" + filename;
  if (req.url === path) {
    downloads.add(name);
    return res.writeHead(200, { "content-type": "application/octet-stream" }).end(body);
  }
  const dist = {
    tarball: registry + path,
    integrity: "sha512-" + createHash("sha512").update(body).digest("base64"),
  };
  res.setHeader("content-type", "application/json");
  res.end(
    JSON.stringify({
      name,
      "dist-tags": { latest: metadata.version },
      versions: { [metadata.version]: { ...metadata, dist } },
    }),
  );
});
const cwd = await mkdtemp(join(tmpdir(), "tailpack registry "));
await new Promise((ok, fail) => server.once("error", fail).listen(0, "127.0.0.1", ok));
const registry = "http://127.0.0.1:" + server.address().port;
try {
  await writeFile(join(cwd, "package.json"), '{"name":"fixture","private":true}');
  const config = join(cwd, ".npmrc");
  await writeFile(config, `registry=${registry}/\n@crosswindcss:registry=${registry}/\n`);
  const win = process.platform === "win32";
  const npm = async (stage, args) => {
    const cache = join(cwd, stage);
    await mkdir(cache);
    const argv = win
      ? [join(dirname(process.execPath), "node_modules/npm/bin/npm-cli.js"), ...args]
      : args;
    const result = await promisify(execFile)(win ? process.execPath : "npm", argv, {
      cwd,
      env: {
        ...process.env,
        npm_config_cache: cache,
        npm_config_userconfig: join(cwd, "empty"),
        npm_config_registry: registry,
        npm_config_audit: "false",
        npm_config_fund: "false",
        npm_config_update_notifier: "false",
        npm_config_ignore_scripts: "true",
      },
      timeout: 60_000,
    });
    return result.stdout;
  };
  await npm("install-cache", ["install", "-D", wrapper.name]);
  const lock = JSON.parse(await readFile(join(cwd, "package-lock.json"), "utf8"));
  for (const name of archives.keys()) {
    assert(lock.packages["node_modules/" + name]?.resolved.startsWith(registry + "/"));
  }
  downloads.clear();
  await npm("ci-cache", ["ci"]);
  assert.deepEqual(downloads, new Set([wrapper.name, platform]));
  const installed = await readdir(join(cwd, "node_modules/@crosswindcss"));
  assert.deepEqual(installed.sort(), ["tailpack", platform.split("/")[1]]);
  const demo = await npm("exec-cache", ["exec", "--offline", "--", "tailpack", "demo", "--json"]);
  assert.equal(JSON.parse(demo).selected_without_sources, true);
  console.log(`Wrapper-only install, clean npm ci and offline demo passed on ${platform}`);
} finally {
  server.close();
  await rm(cwd, { recursive: true, force: true });
}
