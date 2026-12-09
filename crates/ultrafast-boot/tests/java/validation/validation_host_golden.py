#!/usr/bin/env python3
"""Compare generated validation metadata with Hibernate Validator 9.1.6.Final."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    fixture = Path(__file__).resolve().parent
    repo = fixture.parents[4]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=repo / "target/debug/ultrafast")
    parser.add_argument("--maven-repository", type=Path, default=Path.home() / ".m2/repository")
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    dependencies = [("jakarta/validation", "jakarta.validation-api", "3.1.1"),
                    ("org/hibernate/validator", "hibernate-validator", "9.1.6.Final"),
                    ("org/jboss/logging", "jboss-logging", "3.6.3.Final"),
                    ("com/fasterxml", "classmate", "1.8.0")]
    jars = [(args.maven_repository / group / art / version / f"{art}-{version}.jar").resolve(strict=True)
            for group, art, version in dependencies]
    classpath = os.pathsep.join(map(str, jars))
    java_home = os.environ.get("JAVA_HOME")

    def java(tool):
        return str(Path(java_home) / "bin" / tool) if java_home else tool

    env = dict(os.environ, CARGO_TARGET_DIR=str(repo / "target/ultrafast-gen/validation-host"),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    with tempfile.TemporaryDirectory(prefix="validation-host-golden-") as temp:
        work = Path(temp)
        oracle = work / "oracle"
        subprocess.run([java("javac"), "--release", "17", "-cp", classpath, "-d", oracle,
                        fixture / "ValidationOracle.java"], check=True)
        cp_text = os.pathsep.join((str(oracle), classpath))
        cp = work / "classpath.txt"
        cp.write_text(cp_text, encoding="utf-8")
        app = work / "app"
        sources = app / "src/main/java"
        sources.mkdir(parents=True)
        source = sources / "ValidationProbe.java"
        shutil.copyfile(fixture / source.name, source)
        classes = work / "classes"
        subprocess.run([java("javac"), "--release", "17", "-cp", cp_text, "-d", classes, source], check=True)
        expected = subprocess.check_output([java("java"), "-Duser.language=en", "-Duser.country=US", "-cp",
                                            os.pathsep.join((str(classes), cp_text)), source.stem])
        command = [args.cli.resolve(), "build", "--java", app, "--classpath", cp]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True)
            if red.returncode != 1 or b"UF0001 unsupported jakarta.validation.constraints.NotBlank" not in red.stderr:
                raise SystemExit(f"missing regression witness: {red.returncode}: {red.stderr!r}")
            print("RED: Hibernate executes the constraints; native NotBlank is UF0001")
            return
        command += ["--mappings", fixture / "mappings", "--adapter-crate",
                    f"ultrafast-boot-host={repo / 'crates/ultrafast-boot/java-adapters'}", "--adapter-crate",
                    f"validation-host-fixture={fixture / 'rust'}"]
        native = subprocess.run([*command, "--out", work / "generated"], env=env, capture_output=True, text=True)
        if native.returncode:
            raise SystemExit(native.stderr)
        actual = subprocess.check_output([native.stdout.strip()])
        if not expected or actual != expected:
            raise SystemExit(f"stdout differs: JVM {expected!r}; native {actual!r}")
        print(f"Bean Validation: {len(actual.splitlines())} identical output lines")
        source.write_text(source.read_text(encoding="utf-8").replace(r"\\d{10}", r"\\d{11}"), encoding="utf-8")
        bad = subprocess.run([*command, "--out", work / "unsupported"], env=env, capture_output=True, text=True)
        if bad.returncode == 0 or not all(token in bad.stderr for token in (
                "UF0100 unsupported", "ValidationProbe.java:", "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"expected native build rejection: {bad.stderr}")
        print("Unsupported pattern rejected at build with the Java annotation origin")


if __name__ == "__main__":
    main()
