#!/usr/bin/env bash
# Differential test: examples/hello-web (Rust) vs difftest/java/hello-web (Spring Boot 4).
# Builds both, starts both on free ports, runs difftest/cases/hello through difftest-runner,
# stops both. Exit code: 0 when every case is identical.
#
# Env: JAVA_HOME (default /opt/homebrew/opt/openjdk when present), JAVA_PORT (18080),
# RUST_PORT (18081), SKIP_BUILD=1 to reuse existing builds.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVA_PORT="${JAVA_PORT:-18080}"
RUST_PORT="${RUST_PORT:-18081}"
LOG_DIR="${LOG_DIR:-$ROOT/target/difftest}"
mkdir -p "$LOG_DIR"
if [ -z "${JAVA_HOME:-}" ] && [ -d /opt/homebrew/opt/openjdk ]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
JAVA_BIN="${JAVA_HOME:+$JAVA_HOME/bin/}java"

JAVA_PID=""
RUST_PID=""
cleanup() {
  for pid in "$RUST_PID" "$JAVA_PID"; do
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      for _ in $(seq 1 50); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
      done
      kill -9 "$pid" 2>/dev/null || true
    fi
  done
}
trap cleanup EXIT INT TERM

if [ "${SKIP_BUILD:-0}" != "1" ]; then
  echo "== building Rust (hello-web, difftest-runner)"
  (cd "$ROOT" && cargo build -q -p hello-web -p difftest-runner)
  echo "== building Java (difftest/java/hello-web)"
  (cd "$ROOT/difftest/java/hello-web" && ./mvnw -q -DskipTests package)
fi

JAR="$ROOT/difftest/java/hello-web/target/hello-web-0.0.1.jar"
echo "== starting Java on $JAVA_PORT"
"$JAVA_BIN" -jar "$JAR" --server.port="$JAVA_PORT" >"$LOG_DIR/java.log" 2>&1 &
JAVA_PID=$!
echo "== starting Rust on $RUST_PORT"
(cd "$ROOT/examples/hello-web" && exec "$ROOT/target/debug/hello-web" --server.port="$RUST_PORT") >"$LOG_DIR/rust.log" 2>&1 &
RUST_PID=$!

wait_up() {
  local url="$1" pid="$2" name="$3"
  for _ in $(seq 1 600); do
    if curl -s -o /dev/null "$url"; then
      return 0
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "$name exited early; log:" >&2
      cat "$LOG_DIR/$name.log" >&2
      return 1
    fi
    sleep 0.1
  done
  echo "$name did not start within 60s" >&2
  return 1
}
wait_up "http://localhost:$JAVA_PORT/hello" "$JAVA_PID" java
wait_up "http://localhost:$RUST_PORT/hello" "$RUST_PID" rust

echo "== running cases"
set +e
"$ROOT/target/debug/difftest-runner" \
  --left "http://localhost:$JAVA_PORT" \
  --right "http://localhost:$RUST_PORT" \
  --cases "$ROOT/difftest/cases/hello"
STATUS=$?
set -e
exit "$STATUS"
