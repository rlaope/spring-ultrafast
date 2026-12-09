#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 ]]; then
    printf 'Usage: bash %s PETCLINIC_CHECKOUT OUTPUT_DIR\n' "$0" >&2
    exit 2
fi
repo=$(cd "$1" && pwd)
out=$2
[[ $(git -C "$repo" rev-parse --short=7 HEAD) == 1a87d29 ]]
git -C "$repo" diff --exit-code HEAD -- src/main/resources
m2=${MAVEN_REPO_LOCAL:-$HOME/.m2/repository}
java=${JAVA_HOME:+$JAVA_HOME/bin/}java
harness=$(cd "$(dirname "$0")" && pwd)
artifacts=(
  org/thymeleaf:thymeleaf:3.1.7.RELEASE
  org/thymeleaf:thymeleaf-spring6:3.1.7.RELEASE
  org/attoparser:attoparser:2.0.10.RELEASE
  org/unbescape:unbescape:1.1.8.RELEASE
  org/slf4j:slf4j-api:2.0.18
  jakarta/servlet:jakarta.servlet-api:6.1.0
)
for artifact in test webmvc web context aop beans expression core jcl; do
    if [[ $artifact != jcl ]]; then artifacts+=("org/springframework:spring-$artifact:7.0.11"); fi
done
artifacts+=(commons-logging:commons-logging:1.3.6)
classpath="$repo/src/main/resources"
for gav in "${artifacts[@]}"; do
    IFS=: read -r group artifact version <<< "$gav"
    jar="$m2/$group/$artifact/$version/$artifact-$version.jar"
    if [[ ! -f $jar ]]; then printf 'Missing pinned jar: %s\n' "$jar" >&2; exit 1; fi
    classpath="$classpath:$jar"
done
"$java" -Duser.language=en -Duser.country=US -Duser.timezone=UTC -cp "$classpath" "$harness/Oracle.java" "$repo/src/main/resources" "$out"
