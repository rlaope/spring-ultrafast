# Ultrafast Gradle plugin (local composite build)

On a trusted standard Java Gradle project, replace only the Spring Boot plugin
id with `io.github.rlaope.ultrafast`. This build targets the pinned RealWorld
app's Spring Boot 4.1.2; keep its existing version and use a local included
build (nothing is published to the Plugin Portal):

```groovy
id 'io.github.rlaope.ultrafast' version '4.1.2'
```

```sh
ULTRAFAST=/absolute/path/to/ultrafast \
  ./gradlew --include-build /absolute/path/to/spring-ultrafast/plugins/gradle build
```

`bootJar` is the native packaging task and is part of `assemble`/`build`.
It produces `build/native/<project-name>` (`.exe` on Windows). It calls
`ultrafast build` once with Gradle's dependency classpath and Java release,
without recursively invoking Gradle. CLI stderr (including source-located
unsupported API diagnostics) remains visible and a failed build does not keep
an old executable. The Java plugin's ordinary `jar` is not the native output.

The plugin imports the Spring Boot 4.1.2 dependency BOM so the existing,
unversioned starter and runtime dependencies keep resolving. Set
`-Pultrafast.bootVersion=...` only when intentionally choosing another Boot
BOM; only 4.1.2 is verified here. Sources and resources use `src/main/java`
and `src/main/resources`. The CLI currently accepts one explicit classpath;
the task uses the runtime artifacts (including runtime-only JDBC drivers),
retains javac's order for shared entries, and does not promote compile-only
artifacts into native runtime facts. Java source references that need a missing
compile-only dependency fail during attribution. The CLI is found
on `PATH` or via `ULTRAFAST` / `-Pultrafast.executable=/path/to/ultrafast`;
`-Pultrafast.mainClass=...` selects a main class if needed. Leave the CLI's
native Cargo target local to the app, or serialize builders that share a
`CARGO_TARGET_DIR`, since the CLI currently emits a common binary name there.

`plugins/gradle/test.sh` exercises the real `build` lifecycle and starts the
translated Boot fixture to check `/probe`. It uses the pinned RealWorld
wrapper and a checkout-built CLI by default.
