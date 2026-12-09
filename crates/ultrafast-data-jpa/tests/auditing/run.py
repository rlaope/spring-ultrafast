#!/usr/bin/env python3
"""Compare the default Spring Data auditing lifecycle on H2."""
import argparse
from datetime import datetime
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
MINIMVC = REPO / "difftest/minimvc"
sys.path.insert(0, str(MINIMVC))
from compare import Case, exchange, server  # type: ignore[import-not-found]

KEYS = (
    "jakarta.persistence.EntityListeners",
    "org.springframework.data.jpa.repository.config.EnableJpaAuditing",
    "org.springframework.data.jpa.domain.support.AuditingEntityListener",
    "org.springframework.data.annotation.CreatedDate",
    "org.springframework.data.annotation.LastModifiedDate",
)
CASES = (
    ("/insert", "original"), ("/load", "original"), ("/noop", "original"),
    ("/update", "changed"), ("/load", "changed"), ("/managed", "managed"), ("/load", "managed"),
)
STAMP = re.compile(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{3}(?:\d{3}){0,2})?Z")


def replay(command, work, label):
    log = work / f"{label}.log"
    with server(command, work, log) as port:
        trace, dates = [], []
        for path, expected in CASES:
            status, headers, cookies, body = exchange(port, Case(path, path), {})
            name, _, stamps = body.decode().partition(":")
            created, _, updated = stamps.partition("|")
            if status != 200 or name != expected or not (STAMP.fullmatch(created) and STAMP.fullmatch(updated)):
                raise AssertionError(f"{label} {path}: {status} {body!r}\n{log.read_text()}")
            def parts(stamp):
                second, _, fraction = stamp[:-1].partition(".")
                return datetime.strptime(second, "%Y-%m-%dT%H:%M:%S"), fraction.ljust(9, "0")

            dates.append((parts(created), parts(updated)))
            trace.append((status, headers, cookies, name))
            if path in ("/noop", "/update"):
                time.sleep(0.03)
    initial, unchanged, merged, managed = dates[1], dates[2], dates[4], dates[6]
    assert dates[0][0] == dates[0][1] and initial[0] == initial[1], dates
    assert unchanged == initial, dates
    # Compare timestamp relationships within one execution, never JVM wall time versus native.
    assert dates[3][1] > dates[3][0] and dates[5][1] > dates[3][1], dates
    assert initial[0] == merged[0] == managed[0] and initial[1] < merged[1] < managed[1], dates
    return trace, log.read_text()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    cli = Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/boot-host"))
    with tempfile.TemporaryDirectory(prefix="rwb-auditing-") as directory:
        work = Path(directory)
        app = work / "app"
        sources = app / "src/main/java/fixture"
        resources = app / "src/main/resources"
        sources.mkdir(parents=True)
        resources.mkdir(parents=True)
        shutil.copy2(HERE / "AuditingProbe.java", sources)
        shutil.copy2(HERE / "schema.sql", resources)
        (resources / "application.properties").write_text(
            "spring.main.banner-mode=off\nspring.main.log-startup-info=false\n"
            "spring.datasource.url=jdbc:h2:mem:auditing-oracle;DB_CLOSE_DELAY=-1;MODE=PostgreSQL;DATABASE_TO_LOWER=TRUE\n"
            "spring.jpa.hibernate.ddl-auto=none\nspring.sql.init.mode=always\n"
            "spring.jpa.show-sql=true\nspring.jpa.open-in-view=false\n", encoding="utf-8")
        shutil.copytree(MINIMVC / ".mvn", app / ".mvn")
        shutil.copy2(MINIMVC / "mvnw", app)
        shutil.copy2(REPO / "crates/ultrafast-boot/tests/java/servlet/pom.xml", app)
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, check=True)
        java = Path(os.environ["JAVA_HOME"]) / "bin/java"
        exe = app / "target/servlet-probe-0.0.1.jar"
        jvm, log = replay([java, "-jar", exe, "--spring.jpa.hibernate.ddl-auto=create", "--spring.sql.init.mode=never"], work, "jvm")
        commands = (("create table audit_entries", 1), ("insert into audit_entries", 1), ("update audit_entries", 2))
        for prefix, count in commands:
            statements = [line for line in log.splitlines() if line.startswith(f"Hibernate: {prefix}")]
            if len(statements) != count or not all(
                "created_at" in sql and "updated_at" in sql for sql in statements
            ):
                raise AssertionError(f"Hibernate {prefix} mismatch: {statements!r}\n{log}")
            print(*statements, sep="\n", flush=True)
        command = [cli, "build", "--java", app]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True, text=True)
            if red.returncode == 0 or not all(f"UF0001 unsupported {key}" in red.stderr for key in KEYS):
                raise AssertionError(f"missing auditing build failure: {red.stderr}")
            print(f"RED: {len(CASES)} JVM witnesses passed; all {len(KEYS)} auditing keys rejected natively")
            return
        build = subprocess.run([*command, "--out", work / "native"], env=env, capture_output=True, text=True)
        if build.returncode:
            raise SystemExit(build.stderr)
        native, log = replay([build.stdout.strip()], work, "native")
        if native != jvm:
            raise AssertionError(f"native differs: {native!r} versus {jvm!r}\n{log}")
        fixture = sources / "AuditingProbe.java"
        fixture.write_text(fixture.read_text().replace("@EnableJpaAuditing", '@EnableJpaAuditing(dateTimeProviderRef = "custom")'))
        rejected = subprocess.run([*command, "--out", work / "unsupported"], env=env, capture_output=True, text=True)
        if rejected.returncode == 0 or not all(text in rejected.stderr for text in (
            "UF0202", "dateTimeProviderRef", "AuditingProbe.java:", "github.com/rlaope/spring-ultrafast/issues/new",
        )):
            raise AssertionError(f"missing located rejection: {rejected.stderr}")
        print(f"H2: {len(CASES)} identical auditing HTTP cases (timestamp shape and lifecycle); custom provider rejected")


if __name__ == "__main__":
    main()
