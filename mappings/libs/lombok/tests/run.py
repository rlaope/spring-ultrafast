#!/usr/bin/env python3
"""Compile untouched sources with real Lombok; compare the native program's stdout."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import urllib.request

VERSION = "1.18.48"
SHA256 = "85477a4655ebb2c074a9099cfb749be454449fee564d4282610df1b85f7c508b"
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lombok-jar", type=Path, help="Use a cached copy of the pinned JAR")
    parser.add_argument("--ultrafast", type=Path, default=REPO / "target/debug/ultrafast")
    args = parser.parse_args()
    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", str(REPO / "target"))
    env.setdefault("CARGO_BUILD_JOBS", "3")
    env["CARGO_INCREMENTAL"] = "0"
    jdk = Path(env["JAVA_HOME"]) / "bin" if "JAVA_HOME" in env else Path()
    with tempfile.TemporaryDirectory(prefix="ultrafast-lombok-") as temp:
        work = Path(temp)
        jar = args.lombok_jar
        if jar is None:
            name = f"lombok-{VERSION}.jar"
            jar = work / name
            url = f"https://repo.maven.apache.org/maven2/org/projectlombok/lombok/{VERSION}/{name}"
            with urllib.request.urlopen(url, timeout=30) as response:
                jar.write_bytes(response.read())
        jar = jar.resolve(strict=True)
        if hashlib.sha256(jar.read_bytes()).hexdigest() != SHA256:
            raise SystemExit(f"not the pinned Lombok {VERSION} JAR: {jar}")
        project = work / "project"
        shutil.copytree(HERE / "src", project / "src")
        shutil.copyfile(HERE / "lombok.config", project / "lombok.config")
        path = project / "src/main/java/LombokProbe.java"
        untouched = path.read_bytes()
        classes = work / "classes"
        classes.mkdir()
        subprocess.run([jdk / "javac", "--release", "17", "-cp", jar, "-processorpath", jar,
                        "-processor", "lombok.launch.AnnotationProcessorHider$AnnotationProcessor",
                        "-d", classes, *sorted(path.parent.rglob("*.java"))], check=True, env=env)
        expected = subprocess.check_output([jdk / "java", "-cp", classes, "LombokProbe"], env=env)
        classpath = work / "classpath"
        classpath.write_text(str(jar), encoding="utf-8")
        build = [args.ultrafast.resolve(), "build", "--java", project, "--classpath", classpath]
        output = work / "generated"
        native = Path(subprocess.check_output(build + ["--out", output], text=True, env=env).strip())
        actual = subprocess.check_output([native], env=env)
        if expected != actual:
            raise SystemExit(f"JVM stdout: {expected!r}\nnative stdout: {actual!r}")
        if path.read_bytes() != untouched:
            raise SystemExit("the front end mutated application sources")
        count = len(expected.splitlines())
        print(f"Lombok {VERSION}: {count}/{count} lines byte-identical")

        lines = untouched.decode().splitlines(keepends=True)
        offset = next(i for i, text in enumerate(lines) if "Counter original =" in text)
        lines.insert(offset, "        System.gc();\n")
        path.write_text("".join(lines), encoding="utf-8")
        result = subprocess.run(build + ["--check-only"], capture_output=True, text=True, env=env)
        diagnostic = f"UF0001 unsupported java.lang.System#gc() at LombokProbe.java:{offset + 1}"
        if result.returncode == 0 or diagnostic not in result.stderr.splitlines()[0] or "github.com/rlaope/spring-ultrafast/issues/new" not in result.stderr:
            raise SystemExit(f"expected original-source diagnostic {diagnostic!r}, got {result.stderr}")
        print(f"Unsupported generated-project call rejected at original LombokProbe.java:{offset + 1}")


if __name__ == "__main__":
    main()
