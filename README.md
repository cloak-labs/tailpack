# Tailpack

Tailpack follows the JavaScript and TypeScript exports you choose and records
their possible Tailwind class names. Give it a Hero that imports Button and
it keeps Button’s hover and disabled styles. An unused dialog in Button’s
file stays out of the selection.

Build a catalog once. Later, select any combination of entries without the
original source tree. Tailwind turns the selected candidates into CSS using
your own theme. Tailpack runs locally and never executes your application.

## Install

Pick one way to install Tailpack. All three run the same [offline demo](https://github.com/crosswind-labs/tailpack/tree/main/examples/basic).
It builds a catalog, deletes its temporary source files and selects the same
classes again. Switch from Hero to FAQ and Button’s hover rule drops out.

### npm

Use [`@crosswindcss/tailpack`](https://www.npmjs.com/package/@crosswindcss/tailpack)
for a project-local CLI. Commit your lockfile so teammates and CI use the same
version. The unscoped `tailpack` npm package belongs to another project.

```sh
npm install -D @crosswindcss/tailpack
npm exec --offline -- tailpack demo
```

Use Node.js 22 or newer and keep optional dependencies enabled. npm selects a
native binary for macOS or Linux on arm64 or x64, or for Windows x64. Linux
binaries require glibc 2.34 or newer.

### Homebrew

Install the prebuilt CLI on macOS or Linux through the [Crosswind tap](https://github.com/crosswind-labs/homebrew-tap).
The formula supports arm64 and x64 and runs without Node.js or Rust.

```sh
brew install crosswind-labs/tap/tailpack
tailpack demo
```

### Cargo

Build [Tailpack](https://crates.io/crates/tailpack) from source with Rust
1.89 or newer. Use this option on systems without a matching binary, including
musl Linux.

```sh
cargo install tailpack
tailpack demo
```

For a reproducible build, use `cargo install tailpack --version 0.1.0 --locked`.
If your shell cannot find `tailpack`, add Cargo’s bin directory to your PATH.
The default on macOS and Linux is `$HOME/.cargo/bin`.

## Try the editable example

Use the standalone binary from any directory. With the npm wrapper, prefix
each `tailpack` command with `npm exec --offline --` in your app.

```sh
tailpack demo --output sample
tailpack explain 'hover:bg-blue-700' --entry hero --config sample/tailpack.json
```

```text
Candidate hover:bg-blue-700

hero
  entry  src/components/index.ts  Hero
  re-export  src/components/hero.tsx  Hero
  import  src/components/primitives.tsx  Button
  declaration buttonStates.ready  src/components/primitives.tsx:2:23
```

The output directory must be new and its parent must exist. The example
includes source files, `tailpack.json`, `catalog.json` and `used.txt`.
Change Button’s classes in `sample/src/components/primitives.tsx`, rebuild
and compare the two selections.

```sh
tailpack build --strict --config sample/tailpack.json --output sample/catalog.json
tailpack select --catalog sample/catalog.json --entry shell --entry hero --output sample/used.txt
tailpack select --catalog sample/catalog.json --entry shell --entry faq --format json
```

To compile just the selected example with an installed Tailwind v4 CLI,
save the following stylesheet as `sample/input.css`.

```css
@import "tailwindcss" source(none);
@source "./used.txt";
```

```sh
npx tailwindcss -i sample/input.css -o sample/site.css --minify
```

In a real app, first register the generated candidate file alongside your
existing sources. Compare a build that excludes just the covered library
files. Keep routes, layouts and other sources until the catalog covers them.
Use `source(none)` only when you can account for the complete source list.
[See Tailwind’s source controls](https://tailwindcss.com/docs/detecting-classes-in-source-files).

The [library and application example](https://github.com/crosswind-labs/tailpack/tree/main/examples/library) demonstrates shipping
a catalog in an npm archive and selecting a component from the installed package.

## Commands

| Command | Output |
| --- | --- |
| `demo` | Human-readable selection and differences. Use `--json` for the candidate lists, fingerprint and source-free check. |
| `build` | Sorted JSON on stdout, progress and diagnostics on stderr. Use `--strict` to fail on notices, `--compact` for one line and `--threads 4` to set the worker count. |
| `select` | One candidate per line or `--format json`. Repeat `--entry` to union multiple entries. Requires only the catalog. |
| `explain` | Look up one exact token with the sources available. Omit `--entry` to check all entries or repeat it to narrow the lookup. Use `--json` to inspect each selected entry’s origins, diagnostics and external modules. |

`build` and `select` write to a file with `--output`. Create the parent directory
first. A failed write leaves the previous file intact. Stop your CI workflow on
a nonzero exit so it cannot deploy old results.

`explain` shows one deterministic import path to each reachable match.
A shared candidate can have several owners. A selected branch describes what
a component could emit. Tailpack cannot tell which branch ran in a browser.
When a candidate is missing, the command exits nonzero. The JSON report still
lists available diagnostics if analysis succeeded. Parse or resolution errors
stop analysis and go to stderr.

JSON locations use zero-based UTF-8 byte offsets, with an exclusive end,
and one-based lines and byte columns. Explicit config candidates and templates
rewritten by preprocessing have no source span. Ordinary catalog builds omit
this tracing information.

## Configuration

Paths are relative to `root`, which is relative to the configuration file.
The default file is `tailpack.json`. Associate it in your editor with the
[version 1 JSON Schema](https://github.com/crosswind-labs/tailpack/blob/main/npm/schema/tailpack.v1.json). The schema ships at
`node_modules/@crosswindcss/tailpack/schema/tailpack.v1.json` in npm projects.

This monorepo example keeps the config in `apps/shop`, uses a local alias and
adds the complete color choices for a runtime variant. Its template entry
explicitly includes the child template.

```json
{
  "version": 1,
  "root": "../..",
  "entries": {
    "shell": { "path": "apps/shop/src/layout.tsx", "exports": ["Layout"] },
    "marketing/hero": {
      "path": "packages/ui/src/index.ts",
      "exports": ["Hero"],
      "candidates": ["bg-red-500", "bg-blue-500"]
    },
    "card": {
      "path": "packages/ui/src/Card.vue",
      "sources": ["packages/ui/src/CardButton.vue"]
    }
  },
  "candidates": ["sr-only"],
  "resolve": {
    "aliases": { "@ui": "packages/ui/src" },
    "tsconfig": "apps/shop/tsconfig.json",
    "external": ["react", "react/*"]
  }
}
```

`entries` are the analysis roots. `path` must name a file that exists.
`exports` defaults to `["*"]`. That value means all runtime exports.
Prefer named exports when a barrel also exports unused components.
`candidates` adds strings that static analysis cannot see.
`sources` names extra files for one entry. Use it for a dynamic import target.
`resolve.external` skips modules that you do not want to scan.
`resolve.aliases` and `tsconfig` follow the same paths as the application.
Unknown fields, missing files, parse errors, and missing exports fail the build.

## Build-time catalog

The output uses `schema_version: 1`.

- `entries.<name>.candidates` is a sorted list of candidate strings.
- `entries.<name>.sources` lists reachable source paths.
- `entries.<name>.assets` lists imported CSS, images, and other assets.
- `entries.<name>.external` lists dependencies that the config skipped.
- `entries.<name>.diagnostics` lists conservative-analysis notices.
- `sources` stores content hashes. It does not store source text.

With the same config, files, resolver inputs and Tailpack version, builds
produce the same bytes. The catalog stores relative paths and omits timestamps.
The extractor is pinned to Tailwind v4.1.18. It may return identifiers such as
`const` alongside utility names. Your Tailwind compiler decides which candidates
emit CSS.

Commit the config and lockfile. In CI, build the catalog and select the
entries before compiling CSS. Refresh source globs before reusing a cached
catalog so a new file can invalidate it. If you cache CSS, include the theme,
selected entries, catalog fingerprint and Tailwind version in the cache key.

## What the analyzer follows

| Operation | What Tailpack includes |
| --- | --- |
| Named or default import, re-export or `export *` | Reachable declarations, their local dependencies, branches and side effects. It skips type-only imports, comments and unrelated shadowed bindings. |
| Object member selection | Static properties when Tailpack can isolate them. Check `property-fallback` notices when it needs a whole declaration. |
| Literal `import('./views').then(m => m.Hero)` | The selected export for this simple form. More complex callbacks can include every export. |
| Literal `require()` or CommonJS exports | Whole-module analysis with a `commonjs-fallback` notice. |
| Non-literal `import()` or `require()` | Analysis fails until the entry supplies `sources`. List every possible target. A notice remains so you can review the coverage. |
| Interpolated class such as `` `bg-${color}-500` `` | Tailpack cannot enumerate the colors. Use a map of complete class strings or add the full tokens to `candidates`. |
| Astro, Vue or Svelte template | The whole selected template, including Svelte `class:` directives and Vue preprocessing. Include child templates and shared scripts in `sources`. |
| JSON module, CSS or other asset | JSON is scanned as a whole. Tailpack records paths for CSS and other assets. |
| External module or export | `external` lists skipped dependencies. Use `resolve.external_exports` for specific names when the consumer provides those styles. |

Use `build --strict` when every notice must fail the build. When an external
dependency supplies styles, check its CSS separately.

## Library

Add `tailpack` to your Rust project with `cargo add tailpack`.

```rust
use tailpack::{Config, build};
use std::path::Path;

let (config, root) = Config::load(Path::new("tailpack.json"))?;
let catalog = build(&config, &root)?;
let candidates = catalog.select(["shell", "marketing/hero"])?;
```

Each `build()` starts with empty caches. Call
`tailpack::explain(&config, &root, "hover:bg-blue-700", &[])` to trace a
candidate across all entries. The CLI accepts `--threads` on `build`.

## Checks

From the crate directory, run the same checks against a source archive or
repository checkout.

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

See [the benchmark guide](https://github.com/crosswind-labs/tailpack/blob/main/benchmarks/README.md) for timing instructions
and [the release checks](https://github.com/crosswind-labs/tailpack/blob/main/RELEASING.md) for platform and browser tests.

## License

Apache-2.0. See [LICENSE](https://github.com/crosswind-labs/tailpack/blob/main/LICENSE).

Parsing uses [Oxc](https://oxc.rs/).
Tailpack includes the [Tailwind CSS extractor](https://github.com/tailwindlabs/tailwindcss/tree/6db2a6d637ed12489f9fd5a64ca394d934eb14f4/crates/oxide)
under its [MIT license](https://github.com/crosswind-labs/tailpack/blob/main/vendor/tailwindcss/LICENSE).
The [source notes](https://github.com/crosswind-labs/tailpack/blob/main/vendor/tailwindcss/README.md)
explain how to reproduce the snapshot.
