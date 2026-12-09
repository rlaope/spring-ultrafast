#!/usr/bin/env python3
"""Run the same persistence-enum program with Jakarta 3.2.0 and the native heap."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    repo = Path(__file__).resolve().parents[4]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=repo / "target/debug/ultrafast")
    parser.add_argument("--jakarta-jar", type=Path, default=Path.home() /
                        ".m2/repository/jakarta/persistence/jakarta.persistence-api/3.2.0/jakarta.persistence-api-3.2.0.jar")
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    jar = str(args.jakarta_jar.resolve(strict=True))
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/jpa-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="jpa-enum-golden-") as temp:
        work = Path(temp)
        app = work / "app"
        sources = app / "src/main/java"
        sources.mkdir(parents=True)
        source = sources / "JpaEnumsProbe.java"
        shutil.copyfile(Path(__file__).with_name(source.name), source)
        cp = work / "classpath.txt"
        cp.write_text(jar, encoding="utf-8")
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", jar, "-d", classes, source], check=True)
        expected = subprocess.check_output([java("java"), "-cp", os.pathsep.join((str(classes), jar)), source.stem])
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            if red.returncode != 1 or b"UF0001 unsupported jakarta.persistence.CascadeType" not in red.stderr:
                raise SystemExit(f"missing regression witness: {red.returncode}: {red.stderr!r}")
            print("RED: JPA enum constants run on JVM; native CascadeType is UF0001")
            return
        native = subprocess.run([*command, "--out", work / "generated"], env=env, capture_output=True, text=True)
        if native.returncode:
            raise SystemExit(native.stderr)
        actual = subprocess.check_output([native.stdout.strip()])
        if not expected or actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(f"Jakarta Persistence enums: {len(actual.splitlines())} identical output lines")


if __name__ == "__main__":
    main()
