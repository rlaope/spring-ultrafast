#!/usr/bin/env bash
# Compare an unchanged, pinned RealWorld JVM build with native Gradle packaging.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
here="$root/difftest/realworld"
ref="${REALWORLD_REF:-$root/../spring-ultrafast-ref/realworld}"
mode=--dropin
if [[ $# -eq 1 && ( $1 == --dropin || $1 == --jvm-only ) ]]; then
  mode=$1
elif [[ $# -ne 0 ]]; then
  printf 'Usage: %s [--jvm-only|--dropin]\n' "$0" >&2
  exit 2
fi

for tool in git npm npx node python3 curl; do
  if ! command -v "$tool" >/dev/null; then
    printf 'Required tool missing: %s (the collection must run with npx newman)\n' "$tool" >&2
    exit 2
  fi
done
if [[ -z ${JAVA_HOME:-} && -d /opt/homebrew/opt/openjdk ]]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
java=${JAVA_HOME:+"$JAVA_HOME/bin/"}java
command -v "$java" >/dev/null
pin=c3db51391d5365ad2795dff4a38f9ab3da1775df
if ! git -C "$ref" cat-file -e "$pin^{commit}"; then
  printf 'RealWorld reference must contain %s: %s\n' "$pin" "$ref" >&2
  exit 2
fi
export PYTHONDONTWRITEBYTECODE=1 npm_config_yes=true
mkdir -p "$root/target/difftest"
work=$(mktemp -d "$root/target/difftest/realworld.XXXXXX")
oracle="$work/jvm"
peer="$work/peer"
mkdir "$oracle" "$peer"
printf 'RealWorld %s %s; logs and reports: %s\n' "$pin" "$mode" "$work"
git -C "$ref" archive "$pin" | tar -x -C "$oracle"
cp -R "$oracle/." "$peer/"

if [[ $mode == --dropin ]]; then
  python3 - "$peer/build.gradle" <<'PY'
from pathlib import Path
import sys

build = Path(sys.argv[1]); original = build.read_bytes()
old = b"    id 'org.springframework.boot' version '4.1.2'\n"
new = old.replace(b"'org.springframework.boot'", b"'io.github.rlaope.ultrafast'")
if original.count(old) != 1:
    raise SystemExit('Expected exactly one pinned Spring Boot plugin id')
build.write_bytes(original.replace(old, new))
PY
  diff_status=0
  git diff --no-index -- "$oracle" "$peer" | tee "$work/source.diff" || diff_status=$?
  [[ $diff_status -eq 1 ]]
  export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
  if [[ -z ${ULTRAFAST:-} ]]; then
    (cd "$root" && cargo build --locked -p ultrafast-cli)
    ULTRAFAST="$root/target/debug/ultrafast"
  fi
  if [[ $ULTRAFAST != /* || ! -x $ULTRAFAST ]]; then
    printf 'ULTRAFAST must name an absolute executable path: %s\n' "$ULTRAFAST" >&2
    exit 2
  fi
  # Keep the exact CLI resolved at startup even when another lane rebuilds it.
  cp "$ULTRAFAST" "$work/ultrafast"
  export ULTRAFAST="$work/ultrafast"
  export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/ultrafast-gen}"
  printf '== Building pinned RealWorld with the local Ultrafast Gradle plugin\n'
  (cd "$peer" && ./gradlew --no-daemon --include-build "$root/plugins/gradle" build -x test) \
    2>&1 | tee "$peer/build.log"
  peer_artifact="$peer/build/native/realworld-spring-boot-java"
  test -x "$peer_artifact"
else
  git diff --no-index -- "$oracle" "$peer"
  (cd "$peer" && ./gradlew --no-daemon bootJar) 2>&1 | tee "$peer/build.log"
  peer_artifact="$peer/build/libs/realworld-spring-boot-java-2.1.1.jar"
fi
(cd "$oracle" && ./gradlew --no-daemon bootJar) 2>&1 | tee "$oracle/build.log"
jvm_artifact="$oracle/build/libs/realworld-spring-boot-java-2.1.1.jar"

# Reuse one URL/port so both Newman reports see the same origin. Each process
# is stopped before the other starts and H2 is private to that process.
port=${REALWORLD_PORT:-$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')}
url="http://127.0.0.1:$port"
args=("--server.port=$port" --server.address=127.0.0.1)
pid=
stop_server() {
  if [[ -n $pid ]]; then
    kill -TERM "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    pid=
  fi
}
trap stop_server EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
wait_up() {
  local log=$1
  for _ in {1..150}; do
    if ! kill -0 "$pid" 2>/dev/null; then break; fi
    if curl --fail --silent --max-time 2 --output /dev/null "$url/tags"; then return 0; fi
    sleep .2
  done
  printf 'RealWorld did not start: %s\n' "$log" >&2
  tail -60 "$log" >&2
  return 1
}

status=0
monotonic_ns() { python3 -c 'import time; print(time.monotonic_ns())'; }
run_side() {
  local app=$1 artifact=$2 started ready size rss
  shift 2
  started=$(monotonic_ns)
  (cd "$app" && exec "$@" "${args[@]}") >"$app/server.log" 2>&1 &
  pid=$!
  wait_up "$app/server.log"
  ready=$(monotonic_ns)
  size=$(wc -c < "$artifact")
  rss=$(ps -o rss= -p "$pid")
  printf '%s bytes=%d http_ready_ms=%d rss_kib=%d\n' \
    "${app##*/}" "$size" "$(( (ready - started) / 1000000 ))" "$rss" | tee -a "$work/metrics.txt"
  printf '== Newman (%s)\n' "${app##*/}"
  # Upstream script invokes npx newman with its original collection and delay.
  # Pass USERNAME explicitly as a Newman global too: some npx environments
  # populate USERNAME themselves before launching the Bash script.
  (cd "$app" && APIURL="$url" USERNAME=conduit_oracle EMAIL=conduit_oracle@example.test \
    PASSWORD=conduit-oracle-password bash doc/run-api-tests.sh \
    --global-var USERNAME=conduit_oracle --timeout-request 10000 \
    --reporters cli,json --reporter-json-export "$app/newman.json") \
    >"$app/newman.log" 2>&1 || status=1
  tail -22 "$app/newman.log"
  python3 "$here/exercise.py" "$port" "$app/extra.json" || status=1
  stop_server
}

run_side "$oracle" "$jvm_artifact" "$java" -jar "$jvm_artifact"
if [[ $mode == --dropin ]]; then
  run_side "$peer" "$peer_artifact" "$peer_artifact"
else
  run_side "$peer" "$peer_artifact" "$java" -jar "$peer_artifact"
fi
python3 "$here/compare.py" "$oracle" "$peer" | tee "$work/comparison.log" || status=1
exit "$status"
