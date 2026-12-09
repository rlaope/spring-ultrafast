#!/usr/bin/env bash
# Build a copy of PetClinic with exactly one added dependency.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
REF="$1"
DEST="$2"
if [ -z "${JAVA_HOME:-}" ] && [ -d /opt/homebrew/opt/openjdk ]; then
  export JAVA_HOME=/opt/homebrew/opt/openjdk
fi
"$HERE/mvnw" -B -q -f "$HERE/pom.xml" -DskipTests install
mkdir -p "$DEST"
rsync -a --delete --exclude .git --exclude target "$REF/" "$DEST/"
python3 - "$DEST/pom.xml" "$HERE/pom.xml" <<'PY'
import pathlib, sys, xml.etree.ElementTree as ET

pom = pathlib.Path(sys.argv[1])
ns = {"m": "http://maven.apache.org/POM/4.0.0"}
starter = ET.parse(sys.argv[2]).getroot()
artifact = {name: starter.findtext(f"m:{name}", namespaces=ns)
            for name in ("groupId", "artifactId", "version")}
original = pom.read_bytes()
anchor = b"\n  <dependencies>\n"
if original.count(anchor) != 1 or artifact["artifactId"].encode() in original:
    raise SystemExit("Expected one untouched top-level PetClinic dependencies section")
xml = "    <dependency>\n" + "".join(
    f"      <{name}>{value}</{name}>\n" for name, value in artifact.items()
) + "    </dependency>\n"
pom.write_bytes(original.replace(anchor, anchor + xml.encode(), 1))
PY
(
  cd "$DEST"
  ./mvnw -B -q -DskipTests -Dcheckstyle.skip=true -Dspring-javaformat.skip=true -Djacoco.skip=true package
)
diff -qr "$REF/src" "$DEST/src"
