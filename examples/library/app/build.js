import { execFileSync } from "node:child_process"
import { readFileSync, writeFileSync } from "node:fs"
import { createRequire } from "node:module"
import { Button } from "@example/ui"

const catalog = createRequire(import.meta.url).resolve("@example/ui/catalog.json")
execFileSync("tailpack", [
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
