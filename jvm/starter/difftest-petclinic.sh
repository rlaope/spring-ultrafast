#!/usr/bin/env bash
# Point the existing PetClinic comparison at the starter jar through an isolated runner tree.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
REF="${PETCLINIC_REF:-$ROOT/../spring-ultrafast-ref/spring-petclinic}"
: "${DATABASE_URL:?Set DATABASE_URL to a disposable PostgreSQL test instance (the harness resets uf_petclinic_java and uf_petclinic_rust)}"
if [ -z "${JAVA_HOME:-}" ] && [ -d /opt/homebrew/opt/openjdk ]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export JAVA_HOME
WORK="$(mktemp -d "${TMPDIR:-/tmp}/ultrafast-starter-difftest.XXXXXXXX")"
printf 'Starter difftest workspace and logs: %s\n' "$WORK"
VANILLA="$WORK/target/difftest/petclinic-java"
CANDIDATE="$WORK/petclinic-starter"
mkdir -p "$VANILLA" "$WORK/difftest/petclinic" "$WORK/apps/petclinic" "$WORK/target/debug"
rsync -a --exclude .git --exclude target "$REF/" "$VANILLA/"
bash "$HERE/build-petclinic.sh" "$REF" "$CANDIDATE"
# Display the single build-file edit; diff exit 1 means differences were printed.
diff -u "$REF/pom.xml" "$CANDIDATE/pom.xml" || test "$?" -eq 1
(
  cd "$VANILLA"
  ./mvnw -B -q -DskipTests -Dcheckstyle.skip=true -Dspring-javaformat.skip=true -Djacoco.skip=true compile
)
cargo build --manifest-path "$ROOT/Cargo.toml" -q -p difftest-runner
for file in run.sh normalize_proxy.py cases; do
  ln -s "$ROOT/difftest/petclinic/$file" "$WORK/difftest/petclinic/$file"
done
ln -s "$ROOT/target/debug/difftest-runner" "$WORK/target/debug/difftest-runner"
ln -s "$HERE/launch-starter-petclinic.sh" "$WORK/target/debug/petclinic"
export ULTRAFAST_STARTER_PETCLINIC="$CANDIDATE"
export JAVA_PORT="${JAVA_PORT:-18490}" RUST_PORT="${RUST_PORT:-18491}"
export JAVA_PROXY_PORT="${JAVA_PROXY_PORT:-18492}" RUST_PROXY_PORT="${RUST_PROXY_PORT:-18493}"
SKIP_BUILD=1 "$WORK/difftest/petclinic/run.sh"
# Both the actual listener and the suite must have run; a silent Java fallback is a failure.
if ! grep -q 'Ultrafast Hyper HTTP/1 listener started' "$WORK/target/difftest/petclinic-rust.log"; then
  printf >&2 'Expected the Hyper connector to handle the candidate requests\n'
  exit 1
fi
