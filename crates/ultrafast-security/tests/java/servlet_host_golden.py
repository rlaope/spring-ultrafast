#!/usr/bin/env python3
"""Compare the servlet filter bridge with Spring Web and Jakarta Servlet on the JVM."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    fixture = Path(__file__).resolve().parent
    repo = fixture.parents[3]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=repo / "target/debug/ultrafast")
    parser.add_argument("--maven-repository", type=Path, default=Path.home() / ".m2/repository")
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    coordinates = [
        *(('org/springframework', f'spring-{part}', '7.0.11') for part in ('core', 'beans', 'context', 'web', 'test')),
        ('jakarta/servlet', 'jakarta.servlet-api', '6.1.0'),
        ('commons-logging', 'commons-logging', '1.3.6'),
    ]
    cp_text = os.pathsep.join(str((args.maven_repository / g / a / v / f'{a}-{v}.jar').resolve(strict=True))
                             for g, a, v in coordinates)
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/security-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="servlet-host-golden-") as temp:
        work = Path(temp)
        app = work / "app"
        sources = app / "src/main/java"
        sources.mkdir(parents=True)
        source = sources / "ServletHostProbe.java"
        shutil.copyfile(fixture / source.name, source)
        cp = work / "classpath.txt"
        cp.write_text(cp_text, encoding="utf-8")
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp_text, "-d", classes, source,
                        fixture / "ServletOracle.java"], check=True)
        expected = subprocess.check_output([java("java"), "-cp", os.pathsep.join((str(classes), cp_text)),
                                            "ServletOracle"])
        generated = work / "generated"
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp]
        if args.baseline:
            result = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            if result.returncode != 1 or b"UF0001 unsupported jakarta.servlet.FilterChain" not in result.stderr:
                raise SystemExit(f"missing regression witness: {result.returncode}: {result.stderr!r}")
            print("RED: JVM runs servlet filters; native FilterChain is UF0001")
            return
        subprocess.run([*command, "--out", generated], env=env, check=True, stdout=subprocess.DEVNULL)
        shutil.copyfile(fixture / "servlet-driver.rs", generated / "src/main.rs")
        actual = subprocess.check_output(["cargo", "run", "--quiet"], cwd=generated, env=env)
        if not expected or actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(f"Servlet filter callbacks: {len(actual.splitlines())} identical output lines")


if __name__ == "__main__":
    main()
