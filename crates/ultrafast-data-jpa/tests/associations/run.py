#!/usr/bin/env python3
"""Compare eager JPA graphs and cascade operations with Spring Boot/Hibernate."""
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
from compare import Case, exchange, server


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--postgres", action="store_true")
    args = parser.parse_args()
    urls = [os.environ.get(f"ASSOCIATIONS_{side}_JDBC_URL", "") for side in ("JVM", "NATIVE")]
    if args.postgres and (not all(url.startswith("jdbc:postgresql:") for url in urls) or urls[0] == urls[1]):
        parser.error("set ASSOCIATIONS_JVM_JDBC_URL and ASSOCIATIONS_NATIVE_JDBC_URL to different empty databases")
    cli = Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0", PYTHONDONTWRITEBYTECODE="1",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/boot-host"))
    with tempfile.TemporaryDirectory(prefix="pc3c-associations-") as directory:
        work = Path(directory)
        app = work / "app"
        sources = app / "src/main/java/fixture"
        resources = app / "src/main/resources"
        sources.mkdir(parents=True)
        resources.mkdir(parents=True)
        shutil.copy2(HERE / "Clinic.java", sources)
        shutil.copy2(HERE / "schema.sql", resources)
        shutil.copy2(HERE / "data.sql", resources)
        (resources / "application.properties").write_text(
            "spring.main.banner-mode=off\nspring.main.log-startup-info=false\n"
            "spring.datasource.url=jdbc:h2:mem:association-oracle;DB_CLOSE_DELAY=-1\n"
            "spring.jpa.hibernate.ddl-auto=none\nspring.sql.init.mode=always\n"
            "spring.jpa.open-in-view=false\n", encoding="utf-8")
        shutil.copytree(MINIMVC / ".mvn", app / ".mvn")
        shutil.copy2(MINIMVC / "mvnw", app)
        shutil.copy2(REPO / "crates/ultrafast-boot/tests/java/servlet/pom.xml", app)
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, check=True)
        exe_jvm = [str(Path(os.environ["JAVA_HOME"]) / "bin/java"), "-jar", str(app / "target/servlet-probe-0.0.1.jar")]
        cases = [
            ("/owner", b"Owner;Alpha(cat):a-first@2026-02-01:z-last@2026-02-03;Zed(-)"),
            ("/vets.txt", b"With:3;Without:0;"),
            ("/page", b"2:With"),
            ("/types", b"cat"),
            ("/add-visit", b"saved"),
            ("/owner", b"Owner;Alpha(cat):a-first@2026-02-01:middle@2026-02-02:z-last@2026-02-03;Zed(-)"),
        ]

        def replay(command, url, label):
            db = [f"--spring.datasource.url={url}"] if args.postgres else []
            with server([*command, *db], work, work / f"{label}.log") as port:
                cookies = {}
                return [exchange(port, Case(path, path), cookies) for path, _ in cases]

        jvm = replay(exe_jvm, urls[0], "jvm")
        if [(r[0], r[3]) for r in jvm] != [(200, body) for _, body in cases]:
            raise SystemExit(f"JVM failed association witnesses: {jvm!r}\n{(work / 'jvm.log').read_text()}")
        command = [cli, "build", "--java", app]
        if args.baseline:
            red = subprocess.run([*command, "--check-only"], env=env, capture_output=True, text=True)
            keys = ("OneToMany", "ManyToOne", "ManyToMany", "JoinColumn", "JoinTable", "OrderBy")
            if red.returncode == 0 or not all(f"UF0001 unsupported jakarta.persistence.{key}" in red.stderr for key in keys):
                raise SystemExit(f"absent association regression witness: {red.stderr}")
            print(f"RED: {len(cases)} JVM witnesses passed; all {len(keys)} annotations rejected natively")
            return
        build = subprocess.run([*command, "--out", work / "native"], env=env, capture_output=True, text=True)
        if build.returncode:
            raise SystemExit(build.stderr)
        actual = replay([build.stdout.strip()], urls[1], "native")
        if actual != jvm:
            raise SystemExit(f"HTTP differs:\nJVM: {jvm!r}\nNative: {actual!r}\n{(work / 'native.log').read_text()}")
        print(f"{'PostgreSQL' if args.postgres else 'H2'}: {len(cases)} identical association HTTP cases")


if __name__ == "__main__":
    main()
