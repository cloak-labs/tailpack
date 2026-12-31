# Releasing Tailpack

The [checks](.github/workflows/release.yml) build five platform archives from
one revision and test each with the npm launcher. The review job assembles
the npm package, checks the artifacts and exercises a wrapper-only installation
against a temporary registry on loopback. The Rust job checks the vendored extractor and installs a clean Cargo archive.
All jobs have read-only access.
They cannot publish packages.

## Test locally

Use Rust, Git and Node 24 with npm. Start with the [Rust tests](README.md#checks).
On Linux, these commands compare the rendered output in Chromium.

```sh
cargo build --locked
node scripts/test-css.mjs --install-browser --output comparison
```

Omit `--install-browser` when Playwright's Chromium shell is available.
For a local platform archive use a clean revision and an empty output folder.
Replace `darwin-arm64` with the target from the workflow. Windows uses
`target/release/tailpack.exe`.

```sh
cargo build --release --locked
node scripts/package.mjs --target darwin-arm64 --binary target/release/tailpack --output artifacts
node scripts/test-package.mjs --native-dir artifacts
```

After changing dependencies, run `cargo audit` and review licenses in
the normal and build dependency trees for all five targets. Update the
notices, any required source archives and their hashes in `third-party`.
Run `node scripts/check-notices.mjs` to check the inventory. The previous
release included the MPL source archive for `bexpand`. Only ship it again
if a future dependency graph includes that package.

## Cargo

Run from a clean checkout of the reviewed revision. Follow the
[extractor refresh instructions](vendor/tailwindcss/README.md) when changing
the pinned upstream revision. The crate must work without a Tailwind checkout,
Python or Node.js on the user's system.

```sh
python3 scripts/vendor-oxide.py --check
cargo package --locked --list
cargo publish --locked --dry-run
```

Inspect the archive in `target/package`. Confirm the extracted package
contains the MIT license, examples and test fixtures. After approval, run
`cargo publish --locked` once with the intended crates.io account. Compare
the public crate checksum with the reviewed file. In an empty directory
use a new install root and test the documented command without `--locked`.

```sh
export CARGO_INSTALL_ROOT="$(mktemp -d)"
cargo install tailpack
"$CARGO_INSTALL_ROOT/bin/tailpack" demo
```

Keep a permanent record of the source commit and crate checksum. A version
already on npm can have a separate Cargo packaging commit. Preserve the tag
that identifies the published binaries. For 0.1.0, `v0.1.0` identifies the
npm and Homebrew binaries and `cargo-v0.1.0` identifies the crate.

## npm and native binaries

1. Use the successful **main** workflow for the reviewed release commit.
   Download its combined `tailpack-<commit>` artifact into a fresh
   `artifacts` directory. Compare the SHA-256 of `manifest.json` with the
   workflow log. Check out the matching commit.
2. Run `node scripts/review.mjs` and `node scripts/test-registry.mjs`.
   When assembling a local review instead, put just the five platform
   archives in the directory and run `node scripts/review.mjs --prepare` first.
3. Confirm publication rights, a working private reporting channel,
   registry identity and write access to the `@crosswindcss` scope.
   Check all package versions before publishing. Dry-run each archive
   with `npm publish --dry-run --ignore-scripts --access public ./artifacts/<filename>`.
4. After approval, publish the exact tarballs in manifest order using
   `npm publish --ignore-scripts --access public ./artifacts/<filename>`.
   Compare each registry tarball with its reviewed digest before continuing.
   A retry may skip an existing version only if its bytes match. Publish
   the wrapper last.
5. Run [Verify published npm packages](.github/workflows/published.yml)
   on the release revision in GitHub Actions. Check all five platforms.
   To repeat one check locally, run `node scripts/test-package.mjs --published`.
   Verify `npm install -D @crosswindcss/tailpack` and the demo with a fresh
   lockfile. Tag the reviewed revision and attach the checksums and npm
   archives to the GitHub release.

## Homebrew

The [tap](https://github.com/crosswind-labs/homebrew-tap) uses the same native
archives as npm. Update the macOS and Linux URLs and SHA-256 digests from the
published GitHub release manifest. Check the notices installed by the formula
against each new archive, including source files when required. Run the
formula tests and verify `brew install crosswind-labs/tap/tailpack` from a
fresh tap before announcing an update.
