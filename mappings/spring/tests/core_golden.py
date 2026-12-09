#!/usr/bin/env python3
"""Run translated Spring Core probes against the real framework on the JVM."""

import argparse
import difflib
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]


def compare(cli, jars, probe, normalize=lambda output: output, java_flags=()):
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    env.setdefault("CARGO_TARGET_DIR", str(REPO / "target/ultrafast-gen"))
    with tempfile.TemporaryDirectory(prefix="spring-core-golden-") as directory:
        work = Path(directory)
        sources = work / "app/src/main/java"
        sources.mkdir(parents=True)
        source = sources / (probe + ".java")
        shutil.copyfile(Path(__file__).with_name(source.name), source)
        classpath = work / "classpath.txt"
        cp = os.pathsep.join(map(str, jars))
        classpath.write_text(cp + "\n", encoding="utf-8")
        classes = work / "classes"
        classes.mkdir()
        subprocess.run([java("javac"), "--release", "17", "-cp", cp, "-d", classes, source], check=True)
        expected = normalize(subprocess.check_output(
            [java("java"), *java_flags, "-cp", str(classes) + os.pathsep + cp, probe]
        ))
        native = subprocess.check_output(
            [cli, "build", "--java", work / "app", "--classpath", classpath, "--out", work / "gen"],
            env=env,
            text=True,
        ).strip()
        actual = normalize(subprocess.check_output([native]))
        if actual != expected or not expected:
            lines = difflib.diff_bytes(difflib.unified_diff, expected.splitlines(True), actual.splitlines(True),
                                       fromfile=b"JVM", tofile=b"native")
            raise SystemExit(b"".join(lines).decode("utf-8", errors="backslashreplace"))
        print(f"{probe}: {len(actual.splitlines())} JVM/native lines identical")


def identity_hashes(output):
    # Only identity tokens at the start of a rendered object vary across VMs.
    return re.sub(rb"(?m)^(\[(?:SpringCoreStyleProbe\.Owner)?@)[0-9a-f]+", rb"\g<1><identity>", output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("spring_core_jar", type=Path)
    parser.add_argument("--cli", type=Path, default=REPO / "target/debug/ultrafast")
    parser.add_argument("--probe", choices=("SpringAssertProbe", "SpringHintsProbe", "SpringCoreStyleProbe"),
                        default="SpringAssertProbe")
    args = parser.parse_args()
    normalize = identity_hashes if args.probe == "SpringCoreStyleProbe" else lambda output: output
    compare(args.cli.resolve(), [args.spring_core_jar.resolve(strict=True)], args.probe, normalize)


if __name__ == "__main__":
    main()
