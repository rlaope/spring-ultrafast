# MiniMVC HTTP differential

This is a Spring Boot 4.2 app with a real H2 database initialized by Boot.
Both launch paths receive identical copies of `pom.xml` and `src/`. It uses
ordinary Spring and Jakarta APIs: configuration properties, bean injection,
MVC model and form binding, Thymeleaf, exception advice, paging, a derived
query and JPQL, cache keys, and database commit/rollback.

```sh
cargo build -p ultrafast-cli --locked
JAVA_HOME=/path/to/jdk difftest/minimvc/run.sh
```

`ULTRAFAST` can select an already built CLI. The default command must build
and launch the native executable; it does not use mapping or classpath flags.
`run.sh --jvm-only` verifies just the JVM oracle and never reports parity.
The harness sends 35 ordered requests to each fresh app. It compares HTTP
status, selected application headers, session-cookie names/attributes, and raw
response bytes. It excludes transport framing, volatile timestamps, and
opaque session IDs, but keeps the redirect path and session-ID marker.

The oracle can run before native support lands. Any unsupported symbol blocks
the default run; the script does not substitute the JVM for the native side.

The Maven launch script and distribution pin are copied unchanged from the
Spring PetClinic repository at `1a87d2987d2cb7bd4247859db286b068cad1c40c`.
