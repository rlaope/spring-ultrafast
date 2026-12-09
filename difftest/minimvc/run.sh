#!/usr/bin/env bash
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd -- "$here/../.." && pwd)
ultrafast=${ULTRAFAST:-"$repo/target/debug/ultrafast"}
java=${JAVA_HOME:+"$JAVA_HOME/bin/"}java
export CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}

if [[ $# -gt 1 || ( $# -eq 1 && $1 != --jvm-only ) ]]; then
    printf 'Usage: %s [--jvm-only]\n' "$0" >&2
    exit 2
fi

# Use separate build roots so both sides receive the exact same app bytes
# without reusing Maven or generated artifacts from an earlier run.
scratch=$(mktemp -d "${TMPDIR:-/tmp}/su-minimvc.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
for variant in jvm native; do
    mkdir -p "$scratch/$variant"
    cp -R "$here/.mvn" "$here/mvnw" "$here/pom.xml" "$here/src" "$scratch/$variant/"
done
(cd "$scratch/jvm" && ./mvnw -q package)
args=(--java "$java" --jar "$scratch/jvm/target/minimvc-0.0.1.jar")
if [[ $# -eq 0 ]]; then
    if [[ ! -x "$ultrafast" ]]; then
        printf 'Missing native CLI: %s (set ULTRAFAST or build -p ultrafast-cli)\n' "$ultrafast" >&2
        exit 2
    fi
    export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$repo/target/ultrafast-gen"}
    binary=$("$ultrafast" build --java "$scratch/native")
    args+=(--native "$binary")
fi
python3 "$here/compare.py" "${args[@]}"
