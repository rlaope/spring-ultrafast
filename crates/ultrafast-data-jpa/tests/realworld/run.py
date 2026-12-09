#!/usr/bin/env python3
"""Compare translated persistence against Hibernate on pinned RealWorld sources and schema."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
PIN = "c3db51391d5365ad2795dff4a38f9ab3da1775df"
sys.path.insert(0, str(REPO / "difftest/minimvc"))
from compare import Case, exchange, server

CASES = (
    ("identity", 200, b"true:true:true:true:jpa-tag:true"),
    ("pages?offset=1&limit=1&sort=id,asc", 200,
     b"2/2/jpa-second:2/2/jpa-second:2/2/jpa-second:2/2/jpa-second"),
    ("pages?offset=1&limit=1&sort=id,desc", 200,
     b"2/2/jpa-first:2/2/jpa-first:2/2/jpa-first:2/2/jpa-first"),
    ("pages?offset=0&limit=1&sort=contents.title.slug,desc", 200,
     b"2/2/jpa-second:2/2/jpa-second:2/2/jpa-second:2/2/jpa-second"),
    ("detached", 200, b"org.hibernate.LazyInitializationException"),
    ("insert-comment", 200, b"true:true"),
    ("audit-storage-precision", 200,
     b"1970-01-01T00:00:00.123456Z/1970-01-01T00:00:00.123457Z/1970-01-01T00:00:00Z"),
    ("reload", 200, b"1:2:true"),
    ("unfollow", 200, b"false"),
    ("unfavorite", 200, b"0"),
    ("reload", 200, b"0:2:false"),
    ("cascade-remove-followees", 200, b"true:true"),
    ("delete", 200, b"deleted"),
    ("missing", 200, b"true"),
)


def replay(command, work, side):
    log = work / f"{side}.log"
    with server(command, work, log) as port:
        return [exchange(port, Case(name, f"/articles/__jpa/{name}"), {})
                for name, _, _ in CASES]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jvm-only", action="store_true")
    args = parser.parse_args()
    ref = Path(os.environ.get("REALWORLD_REF", REPO.parent / "spring-ultrafast-ref/realworld"))
    cli = Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    java = Path(os.environ["JAVA_HOME"]) / "bin/java"
    output = REPO / "target/difftest"
    output.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="realworld-jpa.", dir=output))
    print(f"RealWorld JPA fixture: {work}", flush=True)
    app = work / "app"
    app.mkdir()
    archive = subprocess.check_output(["git", "-C", ref, "archive", PIN])
    subprocess.run(["tar", "-x", "-C", app], input=archive, check=True)
    domain = app / "src/main/java/io/github/raeperd/realworld/domain/article"
    shutil.copy2(HERE / "Probe.java", domain)
    shutil.copy2(HERE / "AuditPrecision.java", domain)
    shutil.copy2(HERE / "UserRemoval.java", domain.parent / "user")
    shutil.copy2(HERE / "data.sql", app / "src/main/resources")
    gradle = ["./gradlew", "--no-daemon"]
    subprocess.run([*gradle, "bootJar"], cwd=app, check=True)
    jars = list((app / "build/libs").glob("*.jar"))
    if len(jars) != 1:
        raise SystemExit(f"Expected one pinned Boot jar, found {jars}")
    jvm = replay([java, "-jar", jars[0]], work, "jvm")
    for (name, status, body), actual in zip(CASES, jvm, strict=True):
        if (status, body) != (actual[0], actual[3]):
            raise SystemExit(f"Hibernate witness {name} expected {(status, body)!r}, got {actual!r}; see {work / 'jvm.log'}")
    print(f"Pinned RealWorld Hibernate/H2: {len(jvm)} witnesses passed", flush=True)
    if args.jvm_only:
        return
    build = app / "build.gradle"
    original = build.read_bytes()
    plugin = b"id 'org.springframework.boot'"
    if original.count(plugin) != 1:
        raise SystemExit("Expected exactly one pinned Boot plugin line")
    build.write_bytes(original.replace(plugin, b"id 'io.github.rlaope.ultrafast'"))
    env = dict(os.environ, ULTRAFAST=str(cli),
               CARGO_TARGET_DIR=os.environ.get("CARGO_TARGET_DIR", str(REPO / "target/ultrafast-gen")),
               CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0")
    subprocess.run([*gradle, "--include-build", REPO / "plugins/gradle", "bootJar"],
                   cwd=app, env=env, check=True)
    native = replay([app / "build/native/realworld-spring-boot-java"], work, "native")
    different = 0
    for (name, _, _), expected, actual in zip(CASES, jvm, native, strict=True):
        if expected != actual:
            print(f"DIFF {name}\n  Hibernate: {expected!r}\n  Native:    {actual!r}")
            different += 1
    print(f"RealWorld JPA: {len(jvm) - different}/{len(jvm)} identical, {different} differences")
    if different:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
