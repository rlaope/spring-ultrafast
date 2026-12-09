"""Helpers for exact JVM/native library differentials using pinned Maven artifacts."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import urllib.request

REPO = Path(__file__).resolve().parents[2]


def arguments(description):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--jars", type=Path, help="Use verified JARs from this directory instead of downloading")
    parser.add_argument("--ultrafast", type=Path, default=REPO / "target/debug/ultrafast")
    return parser.parse_args()


class Differential:
    def __init__(self, args, work, artifacts, sources, resources=()):
        self.work = work
        self.env = dict(os.environ)
        self.env.setdefault("CARGO_TARGET_DIR", str(REPO / "target"))
        self.env.setdefault("CARGO_BUILD_JOBS", "3")
        self.env["CARGO_INCREMENTAL"] = "0"
        self.bin = Path(self.env["JAVA_HOME"]) / "bin" if "JAVA_HOME" in self.env else Path()
        self.jars = []
        for coordinate, checksum in artifacts:
            name = coordinate.rsplit("/", 1)[-1]
            jar = work / name if args.jars is None else args.jars / name
            if args.jars is None:
                url = "https://repo.maven.apache.org/maven2/" + coordinate
                with urllib.request.urlopen(url, timeout=30) as response:
                    jar.write_bytes(response.read())
            jar = jar.resolve(strict=True)
            if hashlib.sha256(jar.read_bytes()).hexdigest() != checksum:
                raise SystemExit(f"checksum mismatch for {coordinate}")
            self.jars.append(str(jar))
        self.project = work / "project"
        self.source = self.project / "src/main/java"
        self.source.mkdir(parents=True)
        self.resources = self.project / "src/main/resources"
        self.resources.mkdir()
        for file in sources:
            shutil.copyfile(file, self.source / file.name)
        for file in resources:
            shutil.copyfile(file, self.resources / file.name)
        self.classes = work / "classes"
        self.classes.mkdir()
        dependencies = work / "classpath"
        dependencies.write_text(os.pathsep.join(self.jars), encoding="utf-8")
        self.build = [args.ultrafast.resolve(), "build", "--java", self.project,
                      "--classpath", dependencies]

    def jvm(self, main, processor=None):
        cp = os.pathsep.join(self.jars)
        options = ["-proc:none"] if processor is None else ["-processorpath", cp, "-processor", processor]
        subprocess.run([self.bin / "javac", "--release", "17", "-cp", cp, *options,
                        "-d", self.classes, *sorted(self.source.rglob("*.java"))],
                       check=True, env=self.env)
        classpath = os.pathsep.join([str(self.classes), str(self.resources), *self.jars])
        return subprocess.check_output([self.bin / "java", "-Dfile.encoding=UTF-8", "-cp", classpath, main], env=self.env)

    def native(self):
        native = Path(subprocess.check_output(self.build + ["--out", self.work / "generated"],
                                              text=True, env=self.env).strip())
        return subprocess.check_output([native], env=self.env)

    def compare(self, title, main, processor=None):
        expected = self.jvm(main, processor)
        actual = self.native()
        if actual != expected:
            raise SystemExit(f"JVM stdout: {expected!r}\nnative stdout: {actual!r}")
        count = len(expected.splitlines())
        print(f"{title}: {count}/{count} lines byte-identical")


def scratch(prefix):
    return tempfile.TemporaryDirectory(prefix=f"ultrafast-{prefix}-")
