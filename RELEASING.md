# Releasing Tailpack

The [checks](.github/workflows/release.yml) build five platform archives from
one revision and test each with the npm launcher. The review job assembles
the npm package, checks the artifacts and exercises a wrapper-only installation
against a temporary registry on loopback. These jobs have read-only access.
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

After any dependency change, check the locked dependency tree with
`cargo audit`. Update the license inventory and source archives in
`third-party`, including the hashes in its manifest. Compare license texts
against the new upstream packages. Check both Cargo and npm versions.

## Review and publish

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
