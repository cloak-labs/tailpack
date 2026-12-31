# @crosswindcss/tailpack

Tailpack follows the JavaScript and TypeScript exports you choose and records
their possible class names. A site can select entries from the resulting catalog
after the original source is gone. Tailwind decides which candidates produce CSS.

Try the example in an empty folder with Node 22 or newer. Install the scoped
package. The unscoped npm package belongs to another project.

```sh
npm install --save-dev @crosswindcss/tailpack
npm exec --offline -- tailpack demo --output sample
npm exec --offline -- tailpack explain 'hover:bg-blue-700' --entry hero --config sample/tailpack.json
npm exec --offline -- tailpack build --strict --config sample/tailpack.json --output sample/catalog.json
npm exec --offline -- tailpack select --catalog sample/catalog.json --entry shell --entry hero --output used.txt
```

The Hero imports Button. Its hover and disabled states stay in `used.txt`.
The unused dialog that shares Button’s file contributes no candidates.
Edit `sample/tailpack.json` to try your own exports. For editor validation, map it to
`node_modules/@crosswindcss/tailpack/schema/tailpack.v1.json` in your editor settings.

The wrapper supports macOS and Linux (glibc 2.34 or newer) on x64 and ARM64,
and Windows x64.
It needs the matching optional platform package. If your install omits it, run
`npm install --include=optional` on the target machine. Other targets, including
musl Linux, can build the source archive with Rust, Cargo and Git.

[See the full configuration guide](https://github.com/crosswind-labs/tailpack#configuration)
and [ship a catalog with a component library](https://github.com/crosswind-labs/tailpack/tree/main/examples/library).

For a standalone CLI, see the [Homebrew and Cargo instructions](https://github.com/crosswind-labs/tailpack#install).

Apache-2.0. The platform packages include third-party notices.
