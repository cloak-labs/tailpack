"""Check the vendored Tailwind extractor or reproduce it from a local Git checkout."""

import argparse
from hashlib import sha256
from pathlib import Path
import re
import subprocess


REVISION = "6db2a6d637ed12489f9fd5a64ca394d934eb14f4"
ROOT = Path(__file__).resolve().parents[1] / "vendor/tailwindcss"
SUMS = ROOT / "SHA256SUMS"
SOURCE = "crates/oxide/src/"
FILES = ["cursor.rs", "extractor", "fixtures/example.html", "scanner/mod.rs", "throughput.rs"]


def adapt(name, data):
    """Keep all extractor code, tests and fixtures. The file walker isn't needed."""
    if not name.endswith(".rs"):
        return data
    source = data.decode()
    if name == "scanner/mod.rs":
        # Extract the complete, unindented top-level preprocessing function.
        source = re.search(r"^pub fn pre_process_input\(.*?^}\n", source, re.M | re.S)[0]
    source = source.replace("crate::", "crate::oxide::")
    if name == "extractor/mod.rs":
        source = source.replace(
            "    pub fn extract_variables_from_css(",
            '    #[expect(dead_code, reason = "Only the upstream CSS scanner calls this method")]\n'
            "    pub fn extract_variables_from_css(",
        )
    if "ClassifyBytes" in source:
        # The upstream derive is a separate, unpublished proc-macro crate.
        # Keep the byte annotations as input to the local Rust macro.
        source = source.replace("use classification_macros::ClassifyBytes;\n", "")
        source, count = re.subn(
            r"^#\[derive\(([^)\n]+), ClassifyBytes\)\]\nenum Class \{\n"
            r"(.*?)^    #\[fallback\]\n    (\w+),\n}",
            r"classify_bytes! {\n#[derive(\1)]\nenum Class {\n\2    default \3,\n}\n}",
            source, flags=re.M | re.S,
        )
        attributes = source.partition("classify_bytes! {")[2].partition("    default ")[0]
        tags = set(re.findall(r"#\[(\w+)", attributes))
        if count != 1 or "ClassifyBytes" in source or tags - {"derive", "bytes", "bytes_range"}:
            raise ValueError(f"Review the new byte classification syntax in {name}")
    return source.encode()


def project(upstream):
    def git(*args):
        return subprocess.check_output(["git", "-C", upstream, *args])

    files = {"LICENSE": git("show", f"{REVISION}:LICENSE")}
    paths = [SOURCE + path for path in FILES]
    for path in git("ls-tree", "-r", "--name-only", REVISION, "--", *paths).decode().splitlines():
        name = path[len(SOURCE):]
        data = git("show", f"{REVISION}:{path}")
        files["src/" + name] = adapt(name, data)
    return files


def checksum(files):
    lines = [f"# tailwindlabs/tailwindcss {REVISION}\n"]
    for name, data in sorted(files.items()):
        lines.append(f"{sha256(data).hexdigest()}  {name}\n")
    return "".join(lines).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="check the complete local snapshot")
    mode.add_argument("--write", action="store_true", help="refresh from a pinned upstream revision")
    parser.add_argument("--upstream", type=Path, help="local tailwindlabs/tailwindcss Git checkout")
    args = parser.parse_args()
    if args.write and not args.upstream:
        parser.error("--write requires --upstream")

    files = project(args.upstream) if args.upstream else None
    if args.write:
        for name, data in files.items():
            target = ROOT / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        SUMS.write_bytes(checksum(files))

    snapshot = {
        path.relative_to(ROOT).as_posix(): path.read_bytes()
        for path in ROOT.rglob("*")
        if path.is_file() and path not in (SUMS, ROOT / "README.md")
    }
    if files is not None and files != snapshot:
        changed = sorted(k for k in files.keys() | snapshot.keys() if files.get(k) != snapshot.get(k))
        raise SystemExit("Differences from pinned Tailwind source: " + ", ".join(changed))
    if SUMS.read_bytes() != checksum(snapshot):
        raise SystemExit("Vendored Tailwind sources differ from SHA256SUMS. See vendor/tailwindcss/README.md.")
    print(f"Verified {len(snapshot)} Tailwind files at {REVISION}")


if __name__ == "__main__":
    main()
