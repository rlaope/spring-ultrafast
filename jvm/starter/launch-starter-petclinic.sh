#!/usr/bin/env bash
# Candidate launcher used by the unchanged difftest/petclinic/run.sh.
set -euo pipefail
cd "${ULTRAFAST_STARTER_PETCLINIC:?Missing starter PetClinic build}"
jars=(target/spring-petclinic-*.jar)
if [ "${#jars[@]}" -ne 1 ] || [ ! -f "${jars[0]}" ]; then
  printf >&2 'Expected exactly one executable PetClinic jar\n'
  exit 1
fi
exec "${JAVA_HOME:+$JAVA_HOME/bin/}java" --enable-native-access=ALL-UNNAMED -jar "${jars[0]}" \
  --spring.profiles.active=postgres "$@"
