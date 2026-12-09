#!/usr/bin/env python3
"""Compare the public CLI's native output with Spring Framework 7.0.11 on the JVM."""

import argparse
import os
import shutil
import subprocess
import tempfile
from pathlib import Path


def main():
    repo = Path(__file__).resolve().parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("spring_core_jar", type=Path)
    parser.add_argument("--cli", type=Path, default=repo / "target/debug/ultrafast")
    args = parser.parse_args()
    jar = args.spring_core_jar.resolve(strict=True)
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen"))
    env.update(CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="3")
    with tempfile.TemporaryDirectory(prefix="spring-text-golden-") as directory:
        work = Path(directory)
        sources = work / "app/src/main/java"
        sources.mkdir(parents=True)
        source = sources / "SpringTextProbe.java"
        shutil.copyfile(Path(__file__).with_name(source.name), source)
        classpath = work / "classpath.txt"
        classpath.write_text(str(jar) + "\n", encoding="utf-8")
        classes = work / "classes"
        classes.mkdir()
        subprocess.run(
            [java("javac"), "--release", "17", "-cp", jar, "-d", classes, source],
            check=True,
        )
        expected = subprocess.check_output(
            [java("java"), "-cp", os.pathsep.join(map(str, (classes, jar))), "SpringTextProbe"]
        )
        native = subprocess.check_output(
            [args.cli.resolve(), "build", "--java", work / "app", "--classpath", classpath,
             "--mappings", repo / "mappings/spring", "--adapter-crate",
             f"ultrafast-spring-adapters={repo / 'crates/ultrafast-context-support/java-adapters'}",
             "--out", work / "gen"],
            env=env,
            text=True,
        ).strip()
        actual = subprocess.check_output([native])
        if actual != expected or not expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(f"StringUtils.hasText(String): {len(actual.splitlines())} JVM/native cases identical")


if __name__ == "__main__":
    main()
