#!/usr/bin/env python3
"""Compare the real Spring formatter binder and translated heap adapter."""

import argparse
import difflib
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]


def oracle_jars(version):
    m2 = Path.home() / ".m2/repository"
    root = m2 / "org/springframework"
    modules = ("aop", "beans", "context", "core", "expression", "web", "webmvc", "test")
    jars = [root / f"spring-{module}/{version}/spring-{module}-{version}.jar" for module in modules]
    jars.extend([
        m2 / "commons-logging/commons-logging/1.3.6/commons-logging-1.3.6.jar",
        m2 / "jakarta/servlet/jakarta.servlet-api/6.1.0/jakarta.servlet-api-6.1.0.jar",
    ])
    return [jar.resolve(strict=True) for jar in jars]


def java(tool):
    home = os.environ.get("JAVA_HOME")
    return str(Path(home) / "bin" / tool) if home else tool


def compare(cli, name, jars):
    with tempfile.TemporaryDirectory(prefix=f"spring-mvc-{name.lower()}-") as path:
        work = Path(path)
        source = work / "java/src/main/java"
        source.mkdir(parents=True)
        probe = source / f"{name}Probe.java"
        shutil.copyfile(HERE / probe.name, probe)
        classes = work / "classes"
        cp = os.pathsep.join(map(str, jars))
        classpath = work / "classpath.txt"
        classpath.write_text(cp + "\n", encoding="utf-8")
        subprocess.run(
            [java("javac"), "--release", "17", "-cp", cp, "-d", classes, probe, HERE / f"{name}Oracle.java"],
            check=True,
        )
        expected = subprocess.check_output([java("java"), "-cp", f"{classes}{os.pathsep}{cp}", f"{name}Oracle"])
        generated = work / "generated"
        env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
        env.setdefault("CARGO_TARGET_DIR", str(REPO / "target/ultrafast-gen/mvc-adapters"))
        subprocess.run(
            [cli, "build", "--java", work / "java", "--classpath", classpath, "--out", generated],
            check=True, env=env,
        )
        drivers = generated / "src/bin"
        drivers.mkdir(exist_ok=True)
        shutil.copyfile(HERE / f"{name.lower()}_driver.rs", drivers / "mvc-oracle.rs")
        actual = subprocess.check_output(
            ["cargo", "run", "--quiet", "--manifest-path", generated / "Cargo.toml", "--bin", "mvc-oracle"], env=env,
        )
        if not expected or actual != expected:
            diff = difflib.diff_bytes(difflib.unified_diff, expected.splitlines(True), actual.splitlines(True),
                                      fromfile=b"JVM", tofile=b"native")
            raise SystemExit(b"".join(diff).decode("utf-8") or "empty oracle output")
        print(f"{name}: {len(actual.splitlines())} JVM/native lines identical")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=REPO / "target/debug/ultrafast")
    parser.add_argument("--spring", default="7.0.11")
    parser.add_argument("--probe", choices=("Formatter", "Locale"), action="append")
    args = parser.parse_args()
    jars = oracle_jars(args.spring)
    for probe in args.probe or ("Formatter", "Locale"):
        compare(args.cli.resolve(), probe, jars)


if __name__ == "__main__":
    main()
