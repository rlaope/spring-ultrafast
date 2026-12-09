#!/usr/bin/env bash
# Differential test: the hand port or native Maven plugin build vs the Spring PetClinic
# reference (Spring Boot 4, Java). The default invocation runs PostgreSQL; --profile default runs
# a read-only subset on Java H2 vs the Rust app's Boot-configured embedded emulation.
#
# Steps: copy the Java reference into target/difftest/petclinic-java (the reference checkout
# is never modified), reset two fresh databases (uf_petclinic_java, uf_petclinic_rust), start
# the Java app with `./mvnw spring-boot:run -Dspring-boot.run.profiles=postgres` and the Rust
# app, each behind difftest/petclinic/normalize_proxy.py, run difftest/petclinic/cases through
# difftest-runner, stop everything.
#
# Env:
#   PETCLINIC_REF   Java reference checkout (default ../spring-ultrafast-ref/spring-petclinic)
#   DATABASE_URL    admin connection (default: the ultrafast-jdbc DEFAULT_URL)
#   JAVA_HOME       default /opt/homebrew/opt/openjdk when present
#   JAVA_PORT/RUST_PORT (18090/18091), JAVA_PROXY_PORT/RUST_PROXY_PORT (18092/18093)
#   SKIP_BUILD=1    reuse the existing hand-port builds
#   ULTRAFAST       absolute path to an existing CLI for --dropin (otherwise build it)
# Exit code: 0 when every case is identical.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/difftest/petclinic"
PROFILE=postgres
DROPIN=0
if [ "$#" -eq 1 ] && [ "$1" = "--dropin" ]; then
  DROPIN=1
  shift
fi
if [ "$#" -gt 0 ]; then
  if [ "$#" -ne 2 ] || [ "$1" != "--profile" ] || { [ "$2" != "postgres" ] && [ "$2" != "default" ]; }; then
    printf 'Usage: %s [--dropin | --profile postgres|default]\n' "$0" >&2
    exit 2
  fi
  PROFILE="$2"
fi
CASES="$HERE/cases"
if [ "$PROFILE" = default ]; then CASES="$HERE/cases-default"; fi
REF="${PETCLINIC_REF:-$ROOT/../spring-ultrafast-ref/spring-petclinic}"
JAVA_PORT="${JAVA_PORT:-18090}"
RUST_PORT="${RUST_PORT:-18091}"
JAVA_PROXY_PORT="${JAVA_PROXY_PORT:-18092}"
RUST_PROXY_PORT="${RUST_PROXY_PORT:-18093}"
WORK="$ROOT/target/difftest"
if [ "$DROPIN" = 1 ]; then WORK="$WORK/dropin"; fi
JAVA_DIR="$WORK/petclinic-java"
NATIVE_DIR="$WORK/petclinic-native"
mkdir -p "$WORK"
if [ -z "${JAVA_HOME:-}" ] && [ -d /opt/homebrew/opt/openjdk ]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
PSQL="$(command -v psql || echo /opt/homebrew/opt/postgresql@17/bin/psql)"

if [ "$PROFILE" = postgres ]; then
  # The admin URL: $DATABASE_URL, else the default the Rust data source uses.
  if [ -z "${DATABASE_URL:-}" ]; then
    DATABASE_URL="$(sed -n 's/^pub const DEFAULT_URL: &str = "\(.*\)";/\1/p' \
      "$ROOT/crates/ultrafast-jdbc/src/datasource.rs")"
  fi
  read -r PG_USER PG_PASS PG_HOST PG_PORT < <(python3 - "$DATABASE_URL" <<'EOF'
import sys, urllib.parse
u = urllib.parse.urlparse(sys.argv[1])
print(urllib.parse.unquote(u.username or "postgres"), urllib.parse.unquote(u.password or ""),
      u.hostname or "localhost", u.port or 5432)
EOF
)
  export PGPASSWORD="$PG_PASS"
fi

PIDS=()
# Called through the EXIT/INT/TERM trap rather than directly.
# shellcheck disable=SC2329
cleanup() {
  for pid in "${PIDS[@]:-}"; do
    [ -n "$pid" ] || continue
    # Each service runs in its own process group (set -m): stop the whole group, which
    # includes the JVM that `mvnw spring-boot:run` forks.
    kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
  done
  for pid in "${PIDS[@]:-}"; do
    [ -n "$pid" ] || continue
    for _ in $(seq 1 100); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    kill -KILL -- "-$pid" 2>/dev/null || kill -KILL "$pid" 2>/dev/null || true
  done
}
trap cleanup EXIT INT TERM
set -m

if [ "$DROPIN" = 1 ]; then
  pin=1a87d2987d2cb7bd4247859db286b068cad1c40c
  if ! git -C "$REF" cat-file -e "$pin^{commit}"; then
    printf 'PetClinic reference must contain %s: %s\n' "$pin" "$REF" >&2
    exit 2
  fi
  mkdir -p "$JAVA_DIR" "$NATIVE_DIR"
  # Sync a git archive rather than building a possibly dirty reference checkout.
  archive=$(mktemp -d "$WORK/source.XXXXXX")
  if ! (git -C "$REF" archive "$pin" | tar -x -C "$archive" &&
        rsync -a --delete -- "$archive/" "$JAVA_DIR/" &&
        rsync -a --delete -- "$archive/" "$NATIVE_DIR/"); then
    rm -rf -- "$archive"
    exit 1
  fi
  rm -rf -- "$archive"
  python3 "$HERE/swap_pom.py" "$JAVA_DIR" "$NATIVE_DIR"
  export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
  packages=(-p difftest-runner)
  if [ -z "${ULTRAFAST:-}" ]; then
    packages+=(-p ultrafast-cli)
    ULTRAFAST="$ROOT/target/debug/ultrafast"
  fi
  export ULTRAFAST
  (cd "$ROOT" && cargo build --locked -q "${packages[@]}")
  if [ ! -x "$ULTRAFAST" ]; then
    printf 'Not an executable CLI: %s\n' "$ULTRAFAST" >&2
    exit 2
  fi
  export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$ROOT/target/ultrafast-gen"}
  "$JAVA_DIR/mvnw" -B -q -f "$ROOT/plugins/maven/pom.xml" install
  MAVEN_TEST_FLAGS=(-B -q -Dmaven.test.skip=true -Dcheckstyle.skip=true
    -Dspring-javaformat.skip=true -Djacoco.skip=true)
  echo "== building unchanged PetClinic with the Ultrafast Maven plugin"
  (cd "$NATIVE_DIR" && ./mvnw "${MAVEN_TEST_FLAGS[@]}" package) 2>&1 | tee "$WORK/native-build.log"
  (cd "$JAVA_DIR" && ./mvnw "${MAVEN_TEST_FLAGS[@]}" package) 2>&1 | tee "$WORK/jvm-build.log"
  python3 "$HERE/swap_pom.py" "$JAVA_DIR" "$NATIVE_DIR" --verify
elif [ "${SKIP_BUILD:-0}" != "1" ]; then
  echo "== building Rust (petclinic, difftest-runner)"
  (cd "$ROOT" && cargo build --locked -q -p petclinic -p difftest-runner)
  echo "== copying the Java reference to $JAVA_DIR"
  mkdir -p "$JAVA_DIR"
  rsync -a --delete --exclude .git --exclude target "$REF/" "$JAVA_DIR/"
  echo "== building Java (./mvnw compile)"
  (cd "$JAVA_DIR" && ./mvnw -B -q -DskipTests -Dcheckstyle.skip=true \
    -Dspring-javaformat.skip=true -Djacoco.skip=true compile)
fi

JAVA_ARGS="--server.port=$JAVA_PORT --spring.devtools.add-properties=false --spring.devtools.restart.enabled=false"
RUST_ARGS=("--server.port=$RUST_PORT")
if [ "$PROFILE" = postgres ]; then
  echo "== resetting databases uf_petclinic_java, uf_petclinic_rust"
  for db in uf_petclinic_java uf_petclinic_rust; do
    "$PSQL" "host=$PG_HOST port=$PG_PORT user=$PG_USER dbname=postgres" -q -v ON_ERROR_STOP=1 \
      -c "DROP DATABASE IF EXISTS $db WITH (FORCE)" -c "CREATE DATABASE $db" >/dev/null
  done
  JAVA_ARGS="$JAVA_ARGS --spring.datasource.url=jdbc:postgresql://$PG_HOST:$PG_PORT/uf_petclinic_java --spring.datasource.username=$PG_USER --spring.datasource.password=$PG_PASS"
  RUST_ARGS+=("--spring.datasource.url=jdbc:postgresql://$PG_HOST:$PG_PORT/uf_petclinic_rust" "--spring.datasource.username=$PG_USER" "--spring.datasource.password=$PG_PASS")
else
  RUST_ARGS+=("--spring.profiles.active=default")
fi

if [ "$DROPIN" = 1 ]; then
  JAVA_COMMAND=${JAVA_HOME:+"$JAVA_HOME/bin/"}java
  JAVA_JAR="$JAVA_DIR/target/spring-petclinic-4.0.0-SNAPSHOT.jar"
  RUST_BINARY="$NATIVE_DIR/target/spring-petclinic"
  start_time() { python3 -c 'import time; print(time.monotonic_ns())'; }
  # Sample the real process (not a Maven launcher). Measure each side through the
  # same readiness request; starting the other process cannot slow its cold start.
  JAVA_START=$(start_time)
  (cd "$JAVA_DIR" && exec "$JAVA_COMMAND" -jar "$JAVA_JAR" "--spring.profiles.active=$PROFILE" \
    "--server.port=$JAVA_PORT" --spring.devtools.add-properties=false --spring.devtools.restart.enabled=false \
    "--spring.datasource.url=jdbc:postgresql://$PG_HOST:$PG_PORT/uf_petclinic_java" \
    "--spring.datasource.username=$PG_USER" "--spring.datasource.password=$PG_PASS") \
    >"$WORK/petclinic-java.log" 2>&1 &
  PIDS+=("$!")
  JAVA_PID=$!
else
  echo "== starting Java on $JAVA_PORT (spring-boot:run, profile $PROFILE)"
  # spring-boot:run puts spring-boot-devtools on the classpath, and devtools switches on
  # development defaults (stack traces and exception messages in error responses, template
  # cache off, restarts). `spring.devtools.add-properties=false` keeps the production defaults
  # the packaged jar uses, which is what the Rust app implements.
  (cd "$JAVA_DIR" && exec ./mvnw -B -q -Dcheckstyle.skip=true -Dspring-javaformat.skip=true \
    -Djacoco.skip=true spring-boot:run "-Dspring-boot.run.profiles=$PROFILE" \
    "-Dspring-boot.run.arguments=$JAVA_ARGS") \
    >"$WORK/petclinic-java.log" 2>&1 &
  PIDS+=("$!")
  JAVA_PID=$!
fi

if [ "$DROPIN" = 0 ]; then
  echo "== starting Rust on $RUST_PORT"
  (cd "$ROOT/apps/petclinic" && exec "$ROOT/target/debug/petclinic" "${RUST_ARGS[@]}") \
    >"$WORK/petclinic-rust.log" 2>&1 &
  PIDS+=("$!")
  RUST_PID=$!
fi

python3 "$HERE/normalize_proxy.py" "$JAVA_PROXY_PORT" "$JAVA_PORT" &
PIDS+=("$!")
python3 "$HERE/normalize_proxy.py" "$RUST_PROXY_PORT" "$RUST_PORT" &
PIDS+=("$!")

wait_up() {
  local url="$1" pid="$2" name="$3"
  for _ in $(seq 1 1800); do
    if curl --fail --silent --output /dev/null "$url"; then
      return 0
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "$name exited early; log:" >&2
      tail -50 "$WORK/petclinic-$name.log" >&2
      return 1
    fi
    sleep 0.1
  done
  echo "$name did not start within 180s" >&2
  tail -50 "$WORK/petclinic-$name.log" >&2
  return 1
}
wait_up "http://127.0.0.1:$JAVA_PORT/vets" "$JAVA_PID" java
if [ "$DROPIN" = 1 ]; then
  JAVA_READY=$(start_time)
  JAVA_RSS=$(ps -o rss= -p "$JAVA_PID")
  RUST_START=$(start_time)
  echo "== starting native PetClinic on $RUST_PORT (profile $PROFILE)"
  (cd "$NATIVE_DIR" && exec "$RUST_BINARY" "--spring.profiles.active=$PROFILE" "${RUST_ARGS[@]}") \
    >"$WORK/petclinic-rust.log" 2>&1 &
  PIDS+=("$!")
  RUST_PID=$!
fi
wait_up "http://127.0.0.1:$RUST_PORT/vets" "$RUST_PID" rust
if [ "$DROPIN" = 1 ]; then
  RUST_READY=$(start_time)
  RUST_RSS=$(ps -o rss= -p "$RUST_PID")
  python3 - "$JAVA_JAR" "$JAVA_START" "$JAVA_READY" "$JAVA_RSS" \
    "$RUST_BINARY" "$RUST_START" "$RUST_READY" "$RUST_RSS" <<'PY_METRICS' | tee "$WORK/metrics.txt"
import os, sys
for label, (path, start, end, rss) in zip(("JVM", "native"), (sys.argv[1:5], sys.argv[5:9])):
    print(f"{label}: bytes={os.path.getsize(path)} http_startup_ms={(int(end)-int(start))/1e6:.1f} rss_kib={int(rss)}")
PY_METRICS
fi

echo "== running cases"
set +e
"$ROOT/target/debug/difftest-runner" \
  --left "http://127.0.0.1:$JAVA_PROXY_PORT" \
  --right "http://127.0.0.1:$RUST_PROXY_PORT" \
  --cases "$CASES"
STATUS=$?
set -e
exit "$STATUS"
