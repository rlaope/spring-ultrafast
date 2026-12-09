#!/usr/bin/env bash
# Integration test for an existing build-info execution, with no plugin version in the app POM.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(cd -- "$here/../.." && pwd)
maven=${MAVEN:-"$root/difftest/minimvc/mvnw"}
export ULTRAFAST=${ULTRAFAST:-"$root/target/debug/ultrafast"}
if [[ ! -x $ULTRAFAST ]]; then
    printf 'Build ultrafast-cli or set ULTRAFAST to its absolute path.\n' >&2
    exit 2
fi
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3} CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$root/target/ultrafast-gen"}
work=$(mktemp -d "${TMPDIR:-/tmp}/su-maven-test.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
# The fixture never writes into the committed source tree or the app POM.
cp -R "$here/it/package/." "$work/"
"$maven" -B -q -f "$here/pom.xml" install
"$maven" -B -q -f "$work/pom.xml" package
[[ $("$work/target/native-fixture" one two) == 2 ]]
mkdir "$work/unzipped"
unzip -q "$work/target/native-fixture-1-ultrafast.zip" -d "$work/unzipped"
cmp "$work/target/native-fixture" "$work/unzipped/native-fixture"
[[ $("$work/unzipped/native-fixture" one) == 1 ]]
unzip -p "$work/target/native-fixture-1.jar" META-INF/build-info.properties | grep -qx 'build.artifact=native-fixture'
# Also exercise the other goal names in fresh Maven sessions on the same project.
for goal in package repackage; do
    "$maven" -B -q -f "$work/pom.xml" "io.github.rlaope:ultrafast-maven-plugin:0.0.1:$goal"
    [[ $("$work/target/native-fixture" one two three) == 3 ]]
done
# A real unsupported call must make Maven fail with the located compiler diagnostic.
sed 's/System.out.println(Math.max(-1, args.length));/System.gc();/' \
    "$here/it/package/src/main/java/NativeFixture.java" >"$work/src/main/java/NativeFixture.java"
if "$maven" -B -q -f "$work/pom.xml" package >"$work/failure.log" 2>&1; then
    printf 'Expected the native package goal to reject System.gc()\n' >&2
    exit 1
fi
grep -Fq 'UF0001 unsupported java.lang.System#gc() at NativeFixture.java:3' "$work/failure.log"
grep -Fq 'template=unsupported-api.yml' "$work/failure.log"
[[ ! -e "$work/target/native-fixture" && ! -e "$work/target/native-fixture-1-ultrafast.zip" ]]
printf 'Maven fixture: native binary, executable classifier, jar metadata, and fail-closed build verified\n'
