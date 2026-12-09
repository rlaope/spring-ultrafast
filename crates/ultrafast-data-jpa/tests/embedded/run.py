#!/usr/bin/env python3
"""Compare translated JPA persistence with Boot/Hibernate on an H2 schema."""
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
    args = parser.parse_args()
    cli = Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/boot-host"))
    with tempfile.TemporaryDirectory(prefix="rwb-embedded-") as directory:
        work = Path(directory)
        app = work / "app"
        sources = app / "src/main/java/fixture"
        resources = app / "src/main/resources"
        sources.mkdir(parents=True)
        resources.mkdir(parents=True)
        shutil.copy2(HERE / "EmbeddedProbe.java", sources)
        shutil.copy2(HERE / "schema.sql", resources)
        (resources / "application.properties").write_text(
            "spring.main.banner-mode=off\nspring.main.log-startup-info=false\n"
            "spring.datasource.url=jdbc:h2:mem:embedded-oracle;DB_CLOSE_DELAY=-1;MODE=PostgreSQL;DATABASE_TO_LOWER=TRUE\n"
            "spring.jpa.hibernate.ddl-auto=none\nspring.sql.init.mode=always\n"
            "spring.jpa.show-sql=true\nspring.jpa.open-in-view=false\n", encoding="utf-8")
        shutil.copytree(MINIMVC / ".mvn", app / ".mvn")
        shutil.copy2(MINIMVC / "mvnw", app)
        shutil.copy2(REPO / "crates/ultrafast-boot/tests/java/servlet/pom.xml", app)
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, check=True)
        exe_jvm = [str(Path(os.environ["JAVA_HOME"]) / "bin/java"), "-jar", str(app / "target/servlet-probe-0.0.1.jar")]
        cases = [
            ("/insert", b"flat-slug:original:true:true"),
            ("/load", b"flat-slug:original:true:false"),
            ("/update", b"flat-slug:changed:false:false"),
            ("/load", b"flat-slug:changed:false:false"),
            ("/slug", b"flat-slug"),
        ]

        def replay(command, label):
            log = work / f"{label}.log"
            with server(command, work, log) as port:
                cookies = {}
                responses = [exchange(port, Case(path, path), cookies) for path, _ in cases]
            return responses, log.read_text()

        jvm, log = replay([*exe_jvm, "--spring.jpa.hibernate.ddl-auto=create", "--spring.sql.init.mode=never"], "jvm")
        if [(r[0], r[3]) for r in jvm] != [(200, body) for _, body in cases]:
            raise SystemExit(f"JVM failed persistence witnesses: {jvm!r}\n{log}")
        statements = [line for line in log.splitlines() if line.startswith("Hibernate: ")]
        for prefix in ("create table embedded_entries", "insert into embedded_entries", "update embedded_entries"):
            matches = [sql for sql in statements if sql.startswith(f"Hibernate: {prefix}")]
            if not matches or any("modified_in_memory" in sql for sql in matches):
                raise SystemExit(f"unexpected Hibernate {prefix}: {statements!r}")
            print(*matches, sep="\n", flush=True)
        command = [cli, "build", "--java", app]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True, text=True)
            keys = ("Embeddable", "Embedded", "Transient")
            if red.returncode == 0 or not all(f"UF0001 unsupported jakarta.persistence.{key}" in red.stderr for key in keys):
                raise SystemExit(f"missing linkage failure: {red.stderr}")
            print(f"RED: {len(cases)} JVM witnesses passed; all {len(keys)} annotations rejected natively")
            return
        build = subprocess.run([*command, "--out", work / "native"], env=env, capture_output=True, text=True)
        if build.returncode:
            raise SystemExit(build.stderr)
        actual, log = replay([build.stdout.strip()], "native")
        if actual != jvm:
            raise SystemExit(f"HTTP differs:\nJVM: {jvm!r}\nNative: {actual!r}\n{log}")
        print(f"H2: {len(cases)} identical embedded/transient HTTP cases")


if __name__ == "__main__":
    main()
