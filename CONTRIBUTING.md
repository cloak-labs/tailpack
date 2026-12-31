# Contributing

Start from `dev` and open a pull request back to `dev`. For a bug, include a
small fixture with the expected selection and the actual result. Use invented
components and class names if your application is private.

Run the [Rust checks](README.md#checks). For analyzer changes, cover both
the class you expect to keep and the one that should drop out. Changes to
the catalog format or npm launcher also need [consumer checks](RELEASING.md).
Report [sensitive issues privately](SECURITY.md).
