# Drop-in Spring Boot builds

The goal is to build an existing Spring Boot app as a native Rust binary with the same HTTP behavior and Rust-level startup and memory use. Swap `spring-boot-maven-plugin` for `io.github.rlaope:ultrafast-maven-plugin` and run `mvn package`, or swap `org.springframework.boot` for `io.github.rlaope.ultrafast` and run `./gradlew build`. The Java sources and resources stay unchanged. The plugins are under construction; these are target build commands, not installation instructions.

## Architecture

1. **Resolve Java.** Maven and Gradle gather the app's build classpath and invoke `ultrafast build`. `ultrafast-javac` parses Java 17–25 sources under `src/main/java` and resolves names, types, and overloads against those sources and the classpath. It reads `.class` signatures directly from jars and produces typed HIR with fully qualified symbols such as `java.util.List#add(Object)`.
2. **Generate Rust.** `ultrafast-translate` lowers the HIR to a Cargo workspace in `target/ultrafast/gen`. It implements Java's object and language semantics in Rust, including identity, inheritance, null, exceptions, generics, boxing, equality, strings, lambdas, inner classes, statics, enums, and records. It does not execute jar bytecode on a JVM.
3. **Map external symbols.** The registry maps Java types, methods, fields, and annotations to Rust paths or code templates and their required crate features. JDK entries live under `mappings/jdk/`, Spring and Jakarta entries under `mappings/spring/`, and third-party entries under `mappings/libs/<library>/`. An unknown external symbol is `UF0001`, not a stub or fallback.
4. **Wire the application.** Generated code uses the JDK shims (`ultrafast-jdk`), the Spring runtime crates, Boot auto-configuration (`ultrafast-boot`), Data JPA and ORM, Thymeleaf, Security, and Actuator. Annotations drive code generation with Spring semantics. Boot chooses auto-configured beans at build time from the classpath and build-time properties, and reevaluates `@ConditionalOnProperty` at startup where profiles or environment settings can change it.
5. **Keep resources intact.** `application*.properties` and `application*.yml`, `templates/`, `static/`, `messages*.properties`, and `db/**` are copied verbatim and loaded with Spring Boot semantics. WebJars are resolved from classpath jars and served under `/webjars/**`. Translated classes implement `ultrafast_expression::SpelObject` so SpEL and Thymeleaf can read Java-style properties such as `owner.pets` through their getters.

## What supported means

A construct is supported when the translator and runtime preserve its observable Java or Spring behavior, with tests against the real implementation. Parsing a construct or generating compilable Rust is not sufficient. For an app milestone, the only build file change is the plugin swap, the Java tree and resources are unchanged, and differential tests compare the JVM and Rust HTTP responses under the same fixtures and configuration. A passing result covers the tested app revision, profiles, and cases; it is not a guarantee for all apps that use the same dependencies.

An unsupported construct **fails the build**. The diagnostic has this shape and includes a prefilled [unsupported Java API issue](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml):

```text
UF<code> unsupported <what> at <file>:<line>
```

The link carries the available symbol, library, UF code, and snippet information. Review the prefilled text and remove any secrets or private source before submitting. The build must not emit a binary that silently behaves differently or ask you to rewrite the app.

## Roadmap and coverage

| Area | Current evidence or next milestone |
| --- | --- |
| Spring Framework runtime | Partial coverage tracked in the [compatibility ledger](../compat/README.md); the [module map](../README.md#module-map) and [gap notes](compat/) describe what is covered. |
| PetClinic today | The [hand-written Rust port](../apps/petclinic) matched Java in 92 [differential cases](../difftest/petclinic/README.md). The [benchmarks](benchmarks.md) measure that port, not a drop-in build. |
| PetClinic drop-in (Maven) | Build the unchanged upstream sources with only the Maven plugin swapped. Verify all 92 HTTP differential cases and record binary size, startup, and RSS. This milestone exercises Boot auto-configuration, JPA, and Thymeleaf. |
| RealWorld drop-in (Gradle) | Build unchanged upstream sources with only the Gradle plugin ID swapped. Verify responses with the upstream API collection and additional authentication, validation, pagination, and interaction cases. This milestone exercises Boot, JPA, and Security. |
| Wider coverage and release | Use a pinned app corpus to report build results, unsupported symbols, and HTTP smoke comparisons. Grow coverage from those results and publish the build plugins. |
| JVM starter | A separate, planned one-dependency option (`io.github.rlaope:ultrafast-spring-boot-starter`) keeps Spring MVC dispatch on the JVM and uses Rust for HTTP I/O. It is not the native drop-in path. |

## Contribute a mapping

1. Start with the diagnostic's exact Java symbol and overload, its library version, and a minimal reproducer. Verify the expected behavior against the real JVM/library or a corresponding upstream test.
2. Add the entry in the appropriate registry and implement any missing behavior in the runtime crate. Match observable behavior, including exceptions and edge cases. Leave the build error in place if fidelity is not yet possible.
3. Add a regression case that compares translated output with the JVM. For Spring behavior, port the relevant upstream test and record it in the [ledger](../compat/README.md). Follow the [contribution guide](../CONTRIBUTING.md#contributing-a-mapping) for the verification and reporting flow.
