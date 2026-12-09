#!/usr/bin/env bash
# Build a real Boot fixture with only the Gradle plugin id changed.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
ref="${REALWORLD_REF:-$root/../spring-ultrafast-ref/realworld}"
pin=c3db51391d5365ad2795dff4a38f9ab3da1775df
export ULTRAFAST="${ULTRAFAST:-$root/target/debug/ultrafast}"
if [[ -z ${JAVA_HOME:-} && -d /opt/homebrew/opt/openjdk ]]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
export CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/ultrafast-gen}"
mkdir -p "$root/target/difftest"
work=$(mktemp -d "$root/target/difftest/gradle-fixture.XXXXXX")
echo "Gradle fixture logs: $work"
git -C "$ref" archive "$pin" gradlew gradle/wrapper | tar -x -C "$work"
cp -R "$here/fixture/." "$work/"
python3 - "$work/build.gradle" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1]); original = p.read_bytes(); old = b"id 'org.springframework.boot'"
assert original.count(old) == 1
p.write_bytes(original.replace(old, b"id 'io.github.rlaope.ultrafast'"))
PY
(cd "$work" && ./gradlew --no-daemon --include-build "$here" build) 2>&1 | tee "$work/build.log"
binary="$work/build/native/ultrafast-gradle-fixture"
test -x "$binary"
# Check both build-tool inputs and the actual generated runtime facts.
compile="$work/build/ultrafast/classpath.txt"
runtime="$work/build/ultrafast/runtime-classpath.txt"
inputs="$work/build/ultrafast/gen/src/app-inputs.rs"
grep -Eq '(^|/)spring-tx-[^/:]+[.]jar(:|$)' "$compile"
! grep -Eq '(^|/)spring-tx-[^/:]+[.]jar(:|$)' "$runtime" || exit 1
grep -Eq '(^|/)h2-[^/:]+[.]jar(:|$)' "$runtime"
! grep -Eq '(^|/)h2-[^/:]+[.]jar(:|$)' "$compile" || exit 1
grep -q '"org.h2.Driver"' "$inputs"
! grep -q '"org.springframework.transaction.PlatformTransactionManager"' "$inputs" || exit 1
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
"$binary" --server.address=127.0.0.1 "--server.port=$port" >"$work/native.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
ready=0
for _ in {1..100}; do
  if body=$(curl --fail --silent --max-time 2 "http://127.0.0.1:$port/probe"); then
    test "$body" = 'Hello from translated Gradle'
    printf 'Fixture native GET /probe: %s\n' "$body"
    ready=1
    break
  fi
  kill -0 "$pid" 2>/dev/null || break
  sleep .2
done
if [[ $ready -ne 1 ]]; then
  cat "$work/native.log" >&2
  exit 1
fi
kill "$pid"
wait "$pid" 2>/dev/null || true
trap - EXIT

# A second supported build in the same project must not hit a stale workspace.
(cd "$work" && ./gradlew --no-daemon --include-build "$here" bootJar) >"$work/rebuild.log" 2>&1
test -x "$binary"

# Exercise an actual unsupported Java call in this disposable copy. The
# Gradle client must print the CLI's location and issue link, not just exit 1.
python3 - "$work/src/main/java/example/Application.java" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
old = '        return "Hello from translated Gradle";'
source = p.read_text()
assert source.count(old) == 1
p.write_text(source.replace(old, '        java.lang.management.ManagementFactory.getRuntimeMXBean();\n' + old))
PY
if (cd "$work" && ./gradlew --no-daemon --include-build "$here" bootJar) >"$work/unsupported.log" 2>&1; then
  echo 'Expected unsupported Java to fail native packaging' >&2
  exit 1
fi
grep -E 'UF0001.+Application[.]java:[0-9]+' "$work/unsupported.log"
grep -q 'https://github.com/rlaope/spring-ultrafast/issues/new' "$work/unsupported.log"
test ! -e "$binary"
