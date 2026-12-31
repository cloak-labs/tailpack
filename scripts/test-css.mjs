// Exercise the source tree, the catalog-only consumer and the rendered states.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { gzipSync } from "node:zlib";

const { values } = parseArgs({
  options: {
    binary: { type: "string" },
    output: { type: "string" },
    "install-browser": { type: "boolean" },
  },
});
const binary = values.binary
  ? resolve(values.binary)
  : resolve(import.meta.dirname, "../target/debug/tailpack");
const dependencies = {
  "@tailwindcss/cli": "4.3.5",
  tailwindcss: "4.3.5",
  esbuild: "0.25.12",
  playwright: "1.64.1",
  react: "19.2.7",
  "react-dom": "19.2.7",
};
const cwd = mkdtempSync(join(tmpdir(), "tailpack-css-"));
const file = (name) => join(cwd, name);
const require = createRequire(file("package.json"));
const write = (path, contents) => writeFileSync(file(path), contents);
const run = (program, ...args) =>
  execFileSync(program, args, { cwd, encoding: "utf8", timeout: 180_000 });
const edit = "lg:py-24";
const builds = {};

function compile(name, sources) {
  const input = `${name}.input.css`;
  const output = `${name}.css`;
  write(
    input,
    ['@import "tailwindcss" source(none);', ...sources, ""].join("\n"),
  );
  run(
    process.execPath,
    "node_modules/@tailwindcss/cli/dist/index.mjs",
    "-i",
    input,
    "-o",
    output,
    "--minify",
  );
  const css = readFileSync(file(output), "utf8");
  builds[name] = {
    bytes: Buffer.byteLength(css),
    gzip: gzipSync(css).length,
    sha256: createHash("sha256").update(css).digest("hex"),
  };
  return css;
}

function selected(name, entry) {
  const list = run(
    binary,
    "select",
    "--catalog",
    "catalog.json",
    "--entry",
    "shell",
    "--entry",
    entry,
  );
  write(`${name}.txt`, `${list.trimEnd()}\n${edit}\n`);
  return compile(name, [`@source "./${name}.txt";`]);
}

// Render the real components while their source is still available.
function render() {
  const app = `
    import { renderToStaticMarkup } from "react-dom/server";
    import { Shell } from "./fixture/src/shell";
    import { Hero, FAQ } from "./fixture/src/components";
    import { Button } from "./fixture/src/components/primitives";
    const page = body => renderToStaticMarkup(
      <Shell><div className="${edit}">{body}</div></Shell>
    );
    export const hero = page(<><Hero/><Button disabled>Unavailable</Button></>);
    export const faq = page(<><FAQ/><FAQ open/></>);
  `;
  write("app.jsx", app);
  require("esbuild").buildSync({
    entryPoints: [file("app.jsx")],
    outfile: file("render.cjs"),
    bundle: true,
    packages: "external",
    platform: "node",
    jsx: "automatic",
  });
  return require("./render.cjs");
}

async function measure(page, html, css) {
  await page.mouse.move(0, 0);
  await page.setContent(`<!doctype html><style>${css}</style>${html}`);
  const styles = () =>
    page.locator("main, main *").evaluateAll((elements) =>
      elements.map((el) => {
        const style = getComputedStyle(el);
        return [
          el.tagName,
          style.display,
          style.padding,
          style.fontSize,
          style.fontWeight,
          style.backgroundColor,
          style.color,
          style.opacity,
          style.cursor,
          style.borderRadius,
          style.borderBottomWidth,
          style.gap,
          style.gridTemplateColumns,
          el.offsetHeight,
        ];
      }),
    );
  const normal = await styles();
  const button = page.locator("section button");
  if (!(await button.count())) return { normal };
  await button.hover();
  const hover = await styles();
  assert.notDeepEqual(hover, normal, "Hover must change the rendered button");
  return { normal, hover };
}

async function compare({ hero, faq }, whole, files, chosen, switched) {
  const browser = await require("playwright").chromium.launch();
  const observations = {};
  try {
    for (const width of [390, 1280]) {
      const page = await browser.newPage({
        viewport: { width, height: 900 },
        javaScriptEnabled: false,
        offline: true,
      });
      const baseline = await measure(page, hero, whole);
      assert.deepEqual(await measure(page, hero, files), baseline);
      assert.deepEqual(await measure(page, hero, chosen), baseline);
      const answers = await measure(page, faq, whole);
      assert.deepEqual(await measure(page, faq, switched), answers);
      observations[width] = { hero: baseline, faq: answers };
      await page.close();
    }
    return { chromium: browser.version(), observations };
  } finally {
    await browser.close();
  }
}

try {
  run(binary, "demo", "--output", "fixture");
  write(
    "package.json",
    JSON.stringify({ private: true, dependencies }, null, 2),
  );
  run("npm", "install", "--ignore-scripts", "--no-audit", "--no-fund");
  if (values["install-browser"]) {
    execFileSync(
      process.execPath,
      [
        "node_modules/playwright/cli.js",
        "install",
        "--with-deps",
        "chromium",
        "--only-shell",
      ],
      { cwd, stdio: "inherit" },
    );
  }
  const markup = render();
  const cms = `@source inline("${edit}");`;
  const whole = compile("whole", ['@source "./fixture/src";', cms]);
  const files = compile("files", [
    '@source "./fixture/src/shell.tsx";',
    '@source "./fixture/src/components/hero.tsx";',
    '@source "./fixture/src/components/primitives.tsx";',
    cms,
  ]);
  cpSync(file("fixture/catalog.json"), file("catalog.json"));
  if (values.output) {
    mkdirSync(values.output);
    cpSync(file("fixture"), join(values.output, "fixture"), {
      recursive: true,
    });
  }
  rmSync(file("fixture"), { recursive: true });
  const hero = selected("hero", "hero");
  const faq = selected("faq", "faq");
  assert.equal(selected("restored", "hero"), hero);
  for (const css of [whole, files])
    assert(css.includes(".backdrop\\:blur-3xl"));
  for (const css of [hero, faq]) {
    assert(!css.includes(".backdrop\\:blur-3xl"));
    assert(css.includes(".lg\\:py-24"));
  }
  for (const selector of [
    ".opacity-50",
    ".cursor-not-allowed",
    ".hover\\:bg-blue-700:hover",
  ]) {
    assert(hero.includes(selector) && !faq.includes(selector), selector);
  }
  assert(faq.includes(".cursor-pointer") && !hero.includes(".cursor-pointer"));
  const rendered = await compare(markup, whole, files, hero, faq);
  console.table(builds);
  console.log(
    `Chromium ${rendered.chromium} matched at 390px and 1280px with JavaScript disabled.`,
  );
  if (values.output) {
    write(
      "results.json",
      JSON.stringify(
        {
          tailpack: run(binary, "--version").trim(),
          dependencies,
          builds,
          ...rendered,
        },
        null,
        2,
      ),
    );
    for (const name of [
      "app.jsx",
      "package.json",
      "package-lock.json",
      "catalog.json",
      "results.json",
      "hero.txt",
      "faq.txt",
      "restored.txt",
      ...Object.keys(builds).flatMap((key) => [
        `${key}.css`,
        `${key}.input.css`,
      ]),
    ]) {
      cpSync(file(name), join(values.output, name));
    }
  }
} finally {
  rmSync(cwd, { recursive: true, force: true });
}
