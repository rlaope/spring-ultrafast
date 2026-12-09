#!/usr/bin/env python3
"""Compare validation against the real Hibernate Validator via Boot MVC."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
MINIMVC = REPO / "difftest/minimvc"
sys.path.insert(0, str(MINIMVC))
from compare import Case, exchange, server  # type: ignore[import-not-found]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--email", action="store_true", help="run the Email oracle instead of NotNull")
    args = parser.parse_args()
    cli = Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/boot-host"))
    with tempfile.TemporaryDirectory(prefix="rwb-constraints-") as directory:
        work = Path(directory)
        app = work / "app"
        sources = app / "src/main/java/fixture"
        resources = app / "src/main/resources"
        sources.mkdir(parents=True)
        templates = resources / "templates"
        templates.mkdir(parents=True)
        for page in ("accepted", "invalid"):
            (templates / f"{page}.html").write_text(f"<p>{page}</p>\n")
        source = (HERE / "ConstraintProbe.java").read_text()
        (sources / "ConstraintProbe.java").write_text(source.replace("NotNull", "Email") if args.email else source)
        (resources / "application.properties").write_text(
            "spring.main.banner-mode=off\nspring.main.log-startup-info=false\n")
        shutil.copytree(MINIMVC / ".mvn", app / ".mvn")
        shutil.copy2(MINIMVC / "mvnw", app)
        shutil.copy2(HERE / "pom.xml", app)
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, check=True)
        java = Path(os.environ["JAVA_HOME"]) / "bin/java"
        exe = app / "target/constraint-probe-0.0.1.jar"
        if args.email:
            cases = (
                (None, "accepted"), ("", "accepted"), ("person+tag@example.org", "accepted"),
                ("person@example", "accepted"), ("a..b@example.org", "invalid"),
                ("person@-example.org", "invalid"), ("person @example.org", "invalid"),
                ("person@example.org.", "invalid"), ("bad address", "invalid"),
            )
        else:
            cases = ((None, "invalid"), ("", "accepted"), ("value", "accepted"))

        def replay(cmd, name):
            log = work / f"{name}.log"
            with server(cmd, work, log) as port:
                result = []
                for value, expected in cases:
                    form = {} if value is None else {"value": value}
                    actual = exchange(port, Case(str(value), "/check", form=form), {})
                    if (actual[0], actual[3]) != (200, f"<p>{expected}</p>\n".encode()):
                        raise AssertionError(f"{name} {value!r}: {actual!r}\n{log.read_text()}")
                    result.append(actual)
                return result

        jvm = replay([java, "-jar", exe], "jvm")
        command = [cli, "build", "--java", app]
        constraint = "Email" if args.email else "NotNull"
        if args.baseline:
            bad = subprocess.run([*command, "--check-only"], env=env, capture_output=True, text=True)
            if bad.returncode == 0 or f"UF0001 unsupported jakarta.validation.constraints.{constraint}" not in bad.stderr:
                raise AssertionError(f"missing {constraint} linkage failure: {bad.stderr}")
            print(f"RED: {len(cases)} JVM {constraint} witnesses passed; native registry rejected it")
            return
        build = subprocess.run([*command, "--out", work / "native"], env=env, capture_output=True, text=True)
        if build.returncode:
            raise SystemExit(build.stderr)
        native = replay([build.stdout.strip()], "native")
        if native != jvm:
            raise AssertionError(f"HTTP differs:\nJVM: {jvm!r}\nNative: {native!r}")
        print(f"{len(cases)} identical {constraint} MVC HTTP cases")


if __name__ == "__main__":
    main()
