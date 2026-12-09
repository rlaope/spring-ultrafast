---
title: JVM Starter
description: Add one dependency to an existing Spring Boot MVC application to serve HTTP through Hyper (Rust) while the application stays on the JVM.
---

# JVM Starter {#jvm-starter}

The starter is the entry step. The application keeps running on the JVM, unchanged. Only the HTTP engine changes: Hyper (Rust) owns the public TCP listener, HTTP/1 request parsing, keep-alive and response framing. A Tomcat `ProtocolHandler` calls the Rust library through Java's Foreign Function & Memory API and passes each parsed exchange to Tomcat's Coyote adapter. The servlet context, Spring MVC, filters, sessions, error pages, Jackson and data access stay on the JVM. There is no HTTP proxy and no second listener.

::: warning Experimental
The starter is a spike for measuring the approach. Do not use it as a production connector. It is separate from the build-plugin goal: the application still needs a JVM.
:::

## Requirements {#requirements}

- A Spring Boot 4.2 MVC application on Tomcat (the adapter targets Boot 4.2 and its Tomcat 11.0.27 dependency).
- JDK 22 or later to run the application (tested with JDK 26).
- macOS or Linux. Build the starter on the operating system and architecture that will run it; the Maven build compiles and packages the native library. Applications that use the resulting jar do not need Rust.

## Install {#install}

The starter is not published to Maven Central. Build and install the snapshot from a checkout:

```sh
git clone https://github.com/rlaope/spring-ultrafast.git
cd spring-ultrafast
jvm/starter/mvnw -f jvm/starter/pom.xml install
```

## Use {#use}

Add one dependency to the application. Keep the Spring Boot Maven plugin and the Java sources as they are.

```xml
<dependency>
  <groupId>io.github.rlaope</groupId>
  <artifactId>ultrafast-spring-boot-starter</artifactId>
  <version>0.1.0-SNAPSHOT</version>
</dependency>
```

Grant FFM access when you launch the packaged jar:

```sh
java --enable-native-access=ALL-UNNAMED -jar app.jar
```

The log line `Ultrafast Hyper HTTP/1 listener started` confirms the connector. If the native library is missing, startup fails; there is no fallback to Tomcat's Java transport.

## Limits {#limits}

- The bridge is synchronous and buffers whole request and response bodies (10 MiB request and 16 MiB response frame limits).
- TLS, HTTP/2, HTTP compression, extra connectors and custom transport protocols are rejected at startup.
- Servlet async and non-blocking I/O, protocol upgrade, trailers and streaming are not supported.
- Hyper's and Tomcat's transport limits and wire-level error responses are not interchangeable.
- JSON is still produced by Jackson; the starter does not replace it.

## Verify with PetClinic {#verify}

`jvm/starter/difftest-petclinic.sh` runs the PetClinic differential suite with the standard application on one side and the same application plus the starter on the other. It checks that the copied `src/` still matches the reference, and that the right-hand log contains the Hyper listener line. The `JVM starter` CI workflow runs it on Linux against PostgreSQL 17.

```sh
export JAVA_HOME=/path/to/jdk-26
export PETCLINIC_REF=/path/to/spring-petclinic   # pinned revision 1a87d2987d
export DATABASE_URL=postgresql://user:password@127.0.0.1:5432/postgres
bash jvm/starter/difftest-petclinic.sh
```

`DATABASE_URL` must point to a disposable PostgreSQL 17 instance with a role that can create and drop databases; the suite recreates `uf_petclinic_java` and `uf_petclinic_rust`.

For the measured effect on startup, memory and throughput, see the [starter run on the Benchmarks page](../benchmarks.md#starter-run). It is a single, noisy run.

<p class="uf-source">Sources: <code>jvm/starter/README.md</code>, <code>jvm/starter/pom.xml</code>, <code>.github/workflows/starter.yml</code>, <code>bench/results/2026-12-09-apple-m4-pro-14c-with-starter-131707.md</code>.</p>
