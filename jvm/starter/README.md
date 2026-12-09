# Ultrafast Spring Boot starter (experimental)

The starter runs the original Spring Boot application on the JVM. Hyper owns the public TCP listener, HTTP/1 request parsing, keep-alive and response framing. A Tomcat `ProtocolHandler` uses Java's Foreign Function & Memory API to call the Rust library and dispatch parsed exchanges into Tomcat's Coyote adapter. The servlet context, Spring MVC, filters, sessions, error pages, Jackson and data access remain on the JVM. There is no HTTP proxy or second listener. This is separate from the repository's Java-to-Rust build-plugin goal.

## Install and use

Build the snapshot on the machine/OS/architecture that will run it. The Maven lifecycle builds and packages the native library for macOS or Linux; applications need a JDK (22 or later, tested with 26), but not Rust, to run the resulting jar. The adapter targets Spring Boot 4.2 and its Tomcat 11.0.27 dependency.

```sh
jvm/starter/mvnw -f jvm/starter/pom.xml install
```

Add only this dependency to an existing Spring Boot MVC/Tomcat application. Keep the Spring Boot Maven plugin and the Java sources as they are:

```xml
<dependency>
  <groupId>io.github.rlaope</groupId>
  <artifactId>ultrafast-spring-boot-starter</artifactId>
  <version>0.1.0-SNAPSHOT</version>
</dependency>
```

For a packaged Boot jar, grant FFM access at launch with `java --enable-native-access=ALL-UNNAMED -jar app.jar`. The log line `Ultrafast Hyper HTTP/1 listener started` confirms the connector. A missing native library is a startup failure, not a Java transport fallback.

The bridge is synchronous and buffers complete request/response bodies (10 MiB request and 16 MiB response frame limits). Hyper and Tomcat transport limits and wire-level error responses are not interchangeable. TLS, HTTP/2, HTTP compression, extra connectors and custom transport protocols are rejected at startup; servlet async/nonblocking I/O, upgrade, trailers and streaming semantics are not supported. Do not use this spike as a production connector. No serde/Jackson replacement is included.

## Verify PetClinic

Use JDK 26, Rust, Python and the pinned [Spring PetClinic](https://github.com/spring-projects/spring-petclinic/tree/1a87d2987d2cb7bd4247859db286b068cad1c40c) checkout. `DATABASE_URL` must point to a disposable PostgreSQL 17 instance with a role that can create and drop databases. The existing suite recreates `uf_petclinic_java` and `uf_petclinic_rust`; do not run it against a shared instance also running that suite.

```sh
export JAVA_HOME=/opt/homebrew/opt/openjdk  # or your JDK 26
export PETCLINIC_REF=/path/to/spring-petclinic
export DATABASE_URL=postgresql://test:test@127.0.0.1:5432/postgres
bash jvm/starter/difftest-petclinic.sh
```

The wrapper prints the one dependency addition and checks that the copied `src/` still matches the reference. It points the unmodified [`difftest/petclinic/run.sh`](../../difftest/petclinic/run.sh) at the starter jar by symlinking the runner, cases and normalization proxy into a scratch tree and supplying a substitute executable in the candidate slot. The script starts standard PetClinic on the left and the starter-backed jar on the right. The logs and workspace are printed at startup; the wrapper also checks the right-hand log for the Hyper listener. Default ports are 18490–18493 and can be overridden with `JAVA_PORT`, `RUST_PORT`, `JAVA_PROXY_PORT`, `RUST_PROXY_PORT`.

See the [benchmark harness](../../bench/README.md) for the five-target performance comparison.
