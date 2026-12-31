import { execFileSync } from "node:child_process"
import { readFileSync, writeFileSync } from "node:fs"
import { createRequire } from "node:module"
import { Button } from "@example/ui"

const require = createRequire(import.meta.url)
const catalog = require.resolve("@example/ui/catalog.json")
// Node can't execute npm's Windows .cmd shim with execFileSync.
// Use the local launcher when installed, or the standalone binary on PATH.
let launcher
try {
  launcher = require.resolve("@crosswindcss/tailpack/bin/tailpack.mjs")
} catch (error) {
  if (error.code !== "MODULE_NOT_FOUND") throw error
}
execFileSync(launcher ? process.execPath : "tailpack", [
  ...(launcher ? [launcher] : []),
  "select", "--catalog", catalog, "--entry", "button", "--output", "used.txt",
], { stdio: "inherit" })

const tokens = new Set(readFileSync("used.txt", "utf8").split("\n"))
if (!tokens.has("hover:bg-blue-700") || !tokens.has("opacity-50") || tokens.has("backdrop:blur-3xl")) {
  throw new Error("Check the installed @example/ui catalog against its Button export.")
}

writeFileSync("index.html", [
  '<!doctype html><title>Button states</title><link rel="stylesheet" href="./site.css">',
  Button(), Button(true),
].join("\n"))
