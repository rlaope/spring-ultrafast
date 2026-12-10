#!/usr/bin/env python3
"""Stage a prepublication CLI smoke test entirely from Cargo's dry-run archives."""

import argparse
import json
import shlex
import shutil
import subprocess
import tarfile
import tomllib
from pathlib import Path


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, required=True,
                        help="Cargo's target/package/tmp-registry directory")
    parser.add_argument("--out", type=Path, required=True,
                        help="New directory for the extracted sources and Cargo wrapper")
    parser.add_argument("--target-dir", type=Path, required=True,
                        help="Existing shared Cargo build target")
    args = parser.parse_args()
    cargo = shutil.which("cargo")
    if not cargo:
        parser.error("cargo is not on PATH")
    packages = args.packages.resolve()
    out = args.out.resolve()
    out.mkdir()
    sources = out / "sources"
    sources.mkdir()
    patches = {}
    for archive in sorted(packages.glob("*.crate")):
        source = sources / archive.stem
        with tarfile.open(archive, "r:gz") as package:
            package.extractall(sources, filter="data")
        manifest = tomllib.loads((source / "Cargo.toml").read_text())
        crate = manifest["package"]
        name = crate["name"]
        if archive.stem != f"{name}-{crate['version']}" or name in patches:
            raise ValueError(f"unexpected package identity: {archive}")
        patches[name] = source

    if "ultrafast-cli" not in patches:
        raise ValueError("ultrafast-cli archive not found; run the verifying workspace dry-run first")
    config = out / "crates.toml"
    config.write_text("[patch.crates-io]\n" + "".join(
        f'{name} = {{ path = {json.dumps(str(source), ensure_ascii=False)} }}\n'
        for name, source in patches.items()
    ))
    # The CLI's nested Cargo invocations need the same prepublication packages.
    # Use the archive manifests verbatim; only dependency resolution is patched.
    wrapper = out / "cargo-from-packages"
    wrapper.write_text(f'#!/bin/sh\nexec {shlex.quote(cargo)} '
                       f'--config {shlex.quote(str(config))} "$@"\n')
    wrapper.chmod(0o755)
    cli = patches["ultrafast-cli"]
    target = args.target_dir.resolve()
    subprocess.run([str(wrapper), "build", "--bin", "ultrafast", "--target-dir", str(target)],
                   cwd=cli, check=True)
    binary = out / "ultrafast"
    shutil.copy2(target / "debug" / "ultrafast", binary)
    print(f"Built {binary} using {len(patches)} extracted crate archives")
    print(f"Use CARGO={wrapper} ULTRAFAST={binary} for the packaged drop-in test")


if __name__ == "__main__":
    main()
