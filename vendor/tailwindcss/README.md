# Tailwind CSS extractor

These files come from [Tailwind CSS v4.1.18](https://github.com/tailwindlabs/tailwindcss/tree/6db2a6d637ed12489f9fd5a64ca394d934eb14f4/crates/oxide).
Tailwind Labs distributes them under the [MIT license](LICENSE). Keep the
copyright notice and license with copies of this code.

Tailpack uses the extractor, cursor and template preprocessors. The upstream
Rust crate and its byte classification derive are Git dependencies. Including
the required source here lets Cargo install Tailpack from a single crate.

The [import script](../../scripts/vendor-oxide.py) copies the extractor,
fixtures, cursor and test timing helper from the pinned commit. It takes
only `pre_process_input` from the file scanner. It adjusts module paths,
marks the unused CSS-only method and wraps each byte classification enum in
[the local macro](../../src/oxide.rs). That macro builds the same 256-entry
lookup tables at compile time from the upstream byte literals and ranges.
It preserves the fallback variant and gives later annotations precedence.

## Verify or refresh

From the Tailpack root, verify the complete source inventory and its SHA-256
digests offline with Python 3.9 or newer.

```sh
python3 scripts/vendor-oxide.py --check
```

To compare against upstream, point the script at a local Tailwind CSS clone
containing the revision in `REVISION`. It reads the Git objects directly.
Uncommitted changes in that clone have no effect.

```sh
python3 scripts/vendor-oxide.py --check --upstream /path/to/tailwindcss
```

For an upgrade, review the upstream license, extractor, preprocessing
function and [derive](https://github.com/tailwindlabs/tailwindcss/tree/6db2a6d637ed12489f9fd5a64ca394d934eb14f4/crates/classification-macros).
Update the revision in the script, these links and the release notices.
Review the generated diff, including any files upstream removed. The script
reports stale files and leaves removal to the maintainer.

```sh
python3 scripts/vendor-oxide.py --write --upstream /path/to/tailwindcss
python3 scripts/vendor-oxide.py --check --upstream /path/to/tailwindcss
cargo test --locked
cargo package --locked
```

Compare the same inputs with the upstream extractor and the previous release.
Inspect changed candidates before accepting a new snapshot.
