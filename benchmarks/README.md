# Build-time className catalog speed checks

Build an optimized binary before you measure.
Do not compile other work during the timed run.
Keep a copy of the previous binary before you edit the source.
The harness uses the Python 3 standard library.
It uses POSIX resource accounting on macOS and Linux.
The Rust program does not depend on Python.

```sh
cargo build --release --locked
cp target/release/tailpack /tmp/tailpack-before
# Change the source, test it, and build the release binary again.
python3 benchmarks/cli.py \
  --binary before=/tmp/tailpack-before \
  --binary after=target/release/tailpack \
  --config /path/to/tailpack.json \
  --warmups 3 --runs 40 --output /tmp/tailpack-speed.json
```

Each sample starts a new CLI process.
Wall time includes launch, analysis, and the atomic write.
The harness rejects a run when any build-time catalog bytes differ.
Compare builds that use the same build-time catalog version.
The OS file cache is warm. This is not a cold-disk measurement.
`--threads auto,1,4,6` measures more than one thread count.
Results depend on the machine. Tailwind compilation is not part of this check.
