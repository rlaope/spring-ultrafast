#!/usr/bin/env bash
# Differential test: apps/petclinic (spring-ultrafast) vs the Spring PetClinic reference
# (Spring Boot 4, Java) on PostgreSQL. Local only (needs a JDK, Maven Central access the first
# time, and a local PostgreSQL); CI does not run it.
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
#   SKIP_BUILD=1    reuse the existing builds
# Exit code: 0 when every case is identical.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/difftest/petclinic"
REF="${PETCLINIC_REF:-$ROOT/../spring-ultrafast-ref/spring-petclinic}"
JAVA_PORT="${JAVA_PORT:-18090}"
RUST_PORT="${RUST_PORT:-18091}"
JAVA_PROXY_PORT="${JAVA_PROXY_PORT:-18092}"
RUST_PROXY_PORT="${RUST_PROXY_PORT:-18093}"
WORK="$ROOT/target/difftest"
JAVA_DIR="$WORK/petclinic-java"
mkdir -p "$WORK"
if [ -z "${JAVA_HOME:-}" ] && [ -d /opt/homebrew/opt/openjdk ]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
PSQL="$(command -v psql || echo /opt/homebrew/opt/postgresql@17/bin/psql)"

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

PIDS=()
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

if [ "${SKIP_BUILD:-0}" != "1" ]; then
  echo "== building Rust (petclinic, difftest-runner)"
  (cd "$ROOT" && cargo build -q -p petclinic -p difftest-runner)
  echo "== copying the Java reference to $JAVA_DIR"
  mkdir -p "$JAVA_DIR"
  rsync -a --delete --exclude .git --exclude target "$REF/" "$JAVA_DIR/"
  echo "== building Java (./mvnw compile)"
  (cd "$JAVA_DIR" && ./mvnw -B -q -DskipTests -Dcheckstyle.skip=true \
    -Dspring-javaformat.skip=true -Djacoco.skip=true compile)
fi

echo "== resetting databases uf_petclinic_java, uf_petclinic_rust"
for db in uf_petclinic_java uf_petclinic_rust; do
  "$PSQL" "host=$PG_HOST port=$PG_PORT user=$PG_USER dbname=postgres" -q -v ON_ERROR_STOP=1 \
    -c "DROP DATABASE IF EXISTS $db WITH (FORCE)" -c "CREATE DATABASE $db" >/dev/null
done

echo "== starting Java on $JAVA_PORT (spring-boot:run, profile postgres)"
# spring-boot:run puts spring-boot-devtools on the classpath, and devtools switches on
# development defaults (stack traces and exception messages in error responses, template
# cache off, restarts). `spring.devtools.add-properties=false` keeps the production defaults
# the packaged jar uses, which is what the Rust app implements.
(cd "$JAVA_DIR" && exec ./mvnw -B -q -Dcheckstyle.skip=true -Dspring-javaformat.skip=true \
  -Djacoco.skip=true spring-boot:run -Dspring-boot.run.profiles=postgres \
  "-Dspring-boot.run.arguments=--server.port=$JAVA_PORT \
--spring.datasource.url=jdbc:postgresql://$PG_HOST:$PG_PORT/uf_petclinic_java \
--spring.datasource.username=$PG_USER --spring.datasource.password=$PG_PASS \
--spring.devtools.add-properties=false --spring.devtools.restart.enabled=false") \
  >"$WORK/petclinic-java.log" 2>&1 &
PIDS+=("$!")
JAVA_PID=$!

echo "== starting Rust on $RUST_PORT"
(cd "$ROOT/apps/petclinic" && exec "$ROOT/target/debug/petclinic" --server.port="$RUST_PORT" \
  --spring.datasource.url="jdbc:postgresql://$PG_HOST:$PG_PORT/uf_petclinic_rust" \
  --spring.datasource.username="$PG_USER" --spring.datasource.password="$PG_PASS") \
  >"$WORK/petclinic-rust.log" 2>&1 &
PIDS+=("$!")
RUST_PID=$!

python3 "$HERE/normalize_proxy.py" "$JAVA_PROXY_PORT" "$JAVA_PORT" &
PIDS+=("$!")
python3 "$HERE/normalize_proxy.py" "$RUST_PROXY_PORT" "$RUST_PORT" &
PIDS+=("$!")

wait_up() {
  local url="$1" pid="$2" name="$3"
  for _ in $(seq 1 1800); do
    if curl -s -o /dev/null "$url"; then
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
wait_up "http://127.0.0.1:$RUST_PORT/vets" "$RUST_PID" rust

echo "== running cases"
set +e
"$ROOT/target/debug/difftest-runner" \
  --left "http://127.0.0.1:$JAVA_PROXY_PORT" \
  --right "http://127.0.0.1:$RUST_PROXY_PORT" \
  --cases "$HERE/cases"
STATUS=$?
set -e
exit "$STATUS"
