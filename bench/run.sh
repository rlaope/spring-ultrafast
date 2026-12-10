#!/usr/bin/env bash
# Benchmark harness: Spring PetClinic on (a) Spring Boot JVM, (b) Spring Boot JVM with virtual
# threads, (c) Spring Boot GraalVM native image, (d) spring-ultrafast (apps/petclinic),
# (e) unchanged PetClinic from the one-line Maven plug-in swap, (f) Spring Boot JVM with
# the Ultrafast Hyper HTTP starter.
#
# Local only (needs a JDK, Maven Central access, a local PostgreSQL, hyperfine and oha).
# Everything is driven by bench/harness.py (Python 3 stdlib); the report (markdown + SVG
# charts) is generated from the JSON by bench/report.py. See bench/README.md for the method.
#
# Env (all optional):
#   PETCLINIC_REF   Java reference checkout (default ../spring-ultrafast-ref/spring-petclinic)
#   GRAALVM_HOME    GraalVM CE home (default ../spring-ultrafast-ref/graalvm/graalvm-community-*/Contents/Home)
#   DATABASE_URL    admin connection (default: the ultrafast-jdbc DEFAULT_URL)
#   JAVA_HOME       JDK for jvm, vt and starter (default /opt/homebrew/opt/openjdk)
#   TARGETS         comma list out of jvm,vt,native,ultrafast,dropin,starter (default: all six)
#   DROPIN_BIN      stable Maven drop-in executable for the pinned upstream PetClinic
#   DROPIN_COMMIT   full spring-ultrafast build SHA of DROPIN_BIN
#   BENCH_WORK      build artifacts and logs (default: target/bench)
#   BENCH_RESULTS_DIR  result destination (default: bench/results)
#   REPEATS=3 STARTUP_RUNS=10 DURATION=15 WARMUP=30 CONNECTIONS=64 FIXED_RPS=1000 POOL_SIZE=10
#   SKIP_BUILD=1    reuse the existing builds under BENCH_WORK and target/release
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 -B "$ROOT/bench/harness.py" "$@"
