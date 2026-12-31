# Ship a catalog with a component library

The [library entry point](kit/index.js) re-exports Button and Dialog from
[one file](kit/components.js).
Its [prepack script](kit/package.json) builds a catalog and puts it in the
same npm archive as the components. The [app](app/build.js) resolves that
installed package’s `catalog.json` subpath and selects only `button`.
It checks that the hover and disabled states survived and that Dialog’s
backdrop utility stayed out.

Run from this directory with Node and npm. Install `@crosswindcss/tailpack`
in a parent project or put the standalone `tailpack` binary on PATH.
The package is private. These commands pack and install locally, even offline.

```sh
cd kit
npm pack --offline
cd ../app
npm install --offline --no-save --no-package-lock --ignore-scripts ../kit/example-ui-1.0.0.tgz
npm run build
```

Open `used.txt` to inspect the candidates. To compile and view the sample,
install Tailwind v4 alongside the local package. This step needs npm registry
access unless those packages are already cached.

```sh
npm install --no-save --no-package-lock --ignore-scripts \
  ../kit/example-ui-1.0.0.tgz tailwindcss@4 @tailwindcss/cli@4
npm run build
npx tailwindcss -i input.css -o site.css --minify
```

Open `app/index.html` in a browser. Both buttons use the consumer’s theme.
Hover the first one, then compare it with the disabled button.

For a production package, lock the library version and rebuild the catalog
during packaging. Test the packed archive with the matching application.
Avoid copying a catalog from an earlier release. Review candidate values,
relative paths and diagnostics before distributing the file.
