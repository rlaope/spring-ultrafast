#!/usr/bin/env bash
# Benchmark harness: Spring PetClinic on (a) Spring Boot JVM, (b) Spring Boot JVM with virtual
# threads, (c) Spring Boot GraalVM native image, (d) spring-ultrafast (apps/petclinic),
# (e) Spring Boot JVM with the Ultrafast Hyper HTTP starter.
#
# Local only (needs a JDK, Maven Central access, a local PostgreSQL, hyperfine and oha).
# Everything is driven by bench/harness.py (Python 3 stdlib); the report (markdown + SVG
# charts) is generated from the JSON by bench/report.py. See bench/README.md for the method.
#
# Env (all optional):
#   PETCLINIC_REF   Java reference checkout (default ../spring-ultrafast-ref/spring-petclinic)
#   GRAALVM_HOME    GraalVM CE home (default ../spring-ultrafast-ref/graalvm/graalvm-community-*/Contents/Home)
#   DATABASE_URL    admin connection (default: the ultrafast-jdbc DEFAULT_URL)
#   JAVA_HOME       JDK for (a)/(b)/(e) (default /opt/homebrew/opt/openjdk)
#   TARGETS         comma list out of jvm,vt,native,ultrafast,starter (default: all five)
#   REPEATS=3 STARTUP_RUNS=10 DURATION=15 WARMUP=30 CONNECTIONS=64 FIXED_RPS=1000 POOL_SIZE=10
#   SKIP_BUILD=1    reuse the existing builds under target/bench and target/release
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 "$ROOT/bench/harness.py" "$@"
