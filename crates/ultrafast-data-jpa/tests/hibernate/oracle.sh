#!/usr/bin/env bash
# Run from a workstation with the pinned Spring Boot 4.2 PetClinic dependencies cached.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../.." && pwd)
m2=${MAVEN_REPOSITORY:-$HOME/.m2/repository}
java=${JAVA_HOME:+$JAVA_HOME/bin/}java
classpath=
for artifact in \
    org/hibernate/orm/hibernate-core/7.4.15.Final \
    org/hibernate/models/hibernate-models/1.1.2 \
    jakarta/persistence/jakarta.persistence-api/3.2.0 \
    jakarta/transaction/jakarta.transaction-api/2.0.1 \
    jakarta/xml/bind/jakarta.xml.bind-api/4.0.5 \
    org/glassfish/jaxb/jaxb-runtime/4.0.9 \
    org/jboss/logging/jboss-logging/3.6.3.Final \
    com/fasterxml/classmate/1.8.0 \
    net/bytebuddy/byte-buddy/1.18.17 \
    org/antlr/antlr4-runtime/4.13.2 \
    org/postgresql/postgresql/42.7.14; do
    version=${artifact##*/}
    name=${artifact%/*}; name=${name##*/}
    jar=$m2/$artifact/$name-$version.jar
    if [ ! -f "$jar" ]; then printf 'Missing cached jar: %s\n' "$jar" >&2; exit 1; fi
    classpath=${classpath:+$classpath:}$jar
done
DATABASE_URL=${DATABASE_URL:-$(sed -n 's/^pub const DEFAULT_URL: &str = "\(.*\)";/\1/p' "$repo/crates/ultrafast-jdbc/src/datasource.rs")}
export DATABASE_URL
for assignment in JDBC_URL PGUSER PGPASSWORD; do
    value=$(python3 - "$assignment" <<'PY'
import os, sys
from urllib.parse import unquote, urlsplit
url = urlsplit(os.environ['DATABASE_URL'])
print({'JDBC_URL': 'jdbc:postgresql://' + url.netloc.rsplit('@', 1)[-1] + url.path,
       'PGUSER': unquote(url.username or ''), 'PGPASSWORD': unquote(url.password or '')}[sys.argv[1]])
PY
)
    export "$assignment=$value"
done
exec "$java" --class-path "$classpath" "$here/JpqlOracle.java" "$here/fixture.sql" "$here/queries.txt"
