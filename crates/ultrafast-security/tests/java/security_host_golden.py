#!/usr/bin/env python3
"""Compare Spring Security 7.2.0 authority and Customizer on JVM and native."""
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
    parser.add_argument("--maven-repository", type=Path, default=Path.home() / ".m2/repository")
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    dep = args.maven_repository / "org/springframework"
    jars = [dep / "security" / f"spring-security-{name}/7.2.0/spring-security-{name}-7.2.0.jar"
            for name in ("core", "config")]
    jars.append(dep / "spring-core/7.0.11/spring-core-7.0.11.jar")
    cp_text = os.pathsep.join(str(jar.resolve(strict=True)) for jar in jars)
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/security-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="security-host-golden-") as temp:
        work = Path(temp)
        app = work / "app"
        sources = app / "src/main/java"
        sources.mkdir(parents=True)
        source = sources / "SecurityHostProbe.java"
        shutil.copyfile(Path(__file__).with_name(source.name), source)
        cp = work / "classpath.txt"
        cp.write_text(cp_text, encoding="utf-8")
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp_text, "-d", classes, source], check=True)
        argv = ["+customized"]
        expected = subprocess.check_output([java("java"), "-cp", os.pathsep.join((str(classes), cp_text)), source.stem, *argv])
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            if red.returncode != 1 or b"UF0001 unsupported org.springframework.security.core.authority.SimpleGrantedAuthority" not in red.stderr:
                raise SystemExit(f"missing regression witness: {red.returncode}: {red.stderr!r}")
            print("RED: JVM runs authority and customizers; native authority is UF0001")
            return
        native = subprocess.run([*command, "--out", work / "generated"], env=env, capture_output=True, text=True)
        if native.returncode:
            raise SystemExit(native.stderr)
        actual = subprocess.check_output([native.stdout.strip(), *argv])
        if not expected or actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(f"Spring Security: {len(actual.splitlines())} identical output lines")


if __name__ == "__main__":
    main()
