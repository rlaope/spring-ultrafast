---
title: How It Works
description: What a Spring Boot application does when it starts and when it serves a request, and how spring-ultrafast moves those decisions to build time.
---

# How It Works {#how-it-works}

A Spring Boot application decides most of its structure while it starts: which beans exist, how they are wired, which methods are advised, which URL goes to which method. spring-ultrafast makes the same decisions with the same Spring rules, but at build time, and emits them as ordinary Rust code. This page compares the two step by step.

::: info Scope of this page
The runtime crates and the compile-time container described here exist and are tested. The path from unchanged Java sources to a binary (the build plugin) is under construction; this page marks which parts of it exist today.
:::

## What Spring does at startup {#spring-startup}

When `SpringApplication.run` starts a typical Boot web application on the JVM, roughly the following happens before the first request is served:

1. **JVM start.** The JVM loads, verifies and links classes from the application jar and its dependencies. Code starts in the interpreter; the JIT compiles hot methods later.
2. **Auto-configuration.** Boot reads the auto-configuration candidates on the classpath and evaluates their conditions (`@ConditionalOnClass`, `@ConditionalOnMissingBean`, `@ConditionalOnProperty`, …) against the classpath, the bean definitions registered so far and the `Environment`.
3. **Component scanning and dependency injection.** The classpath under the `@SpringBootApplication` package is scanned for stereotypes. Annotations are read through reflection, `BeanDefinition`s are created, constructors are chosen, and dependencies are resolved by type, qualifier and `@Primary`.
4. **Proxies.** Bean post-processors wrap beans that need advice (`@Transactional`, `@Cacheable`, aspects) in JDK dynamic proxies or CGLIB subclasses generated at run time.
5. **Spring Data repositories.** For every repository interface, Spring Data creates an implementation at startup: it parses query method names such as `findByLastNameStartingWith`, prepares JPQL queries, and backs them with a proxy.
6. **URL mapping and Tomcat.** `RequestMappingHandlerMapping` inspects controller methods for `@RequestMapping` variants and registers a `RequestMappingInfo` for each. The embedded Tomcat then opens its connector.

A single request then travels through several layers:

```text
Tomcat connector thread
  → servlet filter chain
  → DispatcherServlet → HandlerMapping lookup → HandlerAdapter
  → argument resolvers → controller method invoked via reflection
  → @Transactional proxy → TransactionInterceptor
  → Spring Data repository proxy → Hibernate (JPQL → SQL, entity hydration)
  → HikariCP → JDBC driver → database
  → return value → HttpMessageConverter (Jackson) → response
```

Every step works, and a warmed-up JIT makes the steady state fast. The cost is paid at startup (scanning, reflection, proxy generation, class loading) and in memory (class metadata, JIT code, object headers, GC headroom).

## The same decisions at build time {#build-time}

spring-ultrafast keeps Spring's rules but evaluates them while building. For an unchanged Java application, the target pipeline is:

```text
src/main/java + build classpath
  │ 1. ultrafast-javac       javac attribution → typed HIR with fully qualified symbols
  ▼
typed HIR  (java.util.List#add(Object), overloads, constants, annotations)
  │ 2. ultrafast-translate   lower HIR to Rust with Java semantics
  │ 3. mapping registry      external Java symbols → Rust paths in runtime crates
  ▼
Cargo workspace (target/ultrafast/gen)
  │ 4. runtime crates        ultrafast-boot, -context, -webmvc, -data-jpa, -thymeleaf, …
  │ 5. resources             application*.yml, templates/, static/, db/** copied verbatim
  ▼
cargo build → native executable
```

1. **Resolve Java.** Maven or Gradle supplies the build classpath and invokes `ultrafast build`. [`ultrafast-javac`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-javac) drives OpenJDK's own compiler to parse and attribute Java 17–25 sources. It reads `.class` signatures from jars and returns a typed HIR in which every reference names its exact symbol and overload. A JDK is needed to build; the resulting binary does not use one.
2. **Generate Rust.** [`ultrafast-translate`](https://github.com/rlaope/spring-ultrafast/tree/main/crates/ultrafast-translate) lowers the HIR to Rust source that implements Java's object model: identity, inheritance, null, exceptions, generics and erasure, boxing, strings as UTF-16, lambdas, inner classes, static initialization, enums and records. It does not execute bytecode.
3. **Map external symbols.** Calls into the JDK, Spring, Jakarta or other libraries are linked through the [mapping registry](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md): TOML entries that bind a Java symbol and descriptor to a Rust function in a runtime crate. A symbol with no entry is a build error (`UF0001`), never a stub.
4. **Wire the application.** Generated code runs on the Spring runtime crates. `ultrafast-boot` chooses auto-configured beans at build time from the classpath and the build-time properties, and keeps a startup plan for conditions that depend on the runtime environment, such as `@ConditionalOnProperty` with profiles.
5. **Keep resources intact.** Configuration, templates, static files, message bundles and SQL scripts are copied byte for byte and loaded with Spring Boot semantics.

The runtime crates (step 4) are built and tested today; the front end and the translator (steps 1–3) run on real projects in check-only mode. Building a complete unchanged application end to end is the open milestone.

### The compile-time container {#container}

For Rust code written against the framework directly, the same moves are already complete. A procedural macro does what component scanning and reflection do at startup:

```text
#[service] struct OrderService { repo: Arc<OrderRepository> }
        │  macro expansion (compile time)
        ▼
inventory::submit!(ComponentRegistration { name: "orderService", define })
        │  define() builds a BeanDefinition: type key, dependencies, scope, qualifiers,
        │  and a factory closure that calls the constructor with resolved Arc<..> fields
        ▼
#[application] struct App;
        │  reads the crate's module tree and fails compilation for a missing bean,
        │  an ambiguous candidate without #[primary], or a constructor cycle
        ▼
ApplicationContext::refresh()   (startup: create singletons in dependency order,
                                 run lifecycle callbacks and post-processors)
```

There is no classpath scan and no reflective constructor call. Advice such as `#[transactional]` is written into the method body by the macro instead of a proxy, so a call from one method of a bean to another method of the same bean is advised too; Spring's proxy mode skips that self-invocation. Details: [`docs/architecture.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/architecture.md).

## One `@GetMapping`, two ways {#getmapping}

The same endpoint from the [hello-web differential test](https://github.com/rlaope/spring-ultrafast/tree/main/difftest), which sends <Fact k="difftest.hello" /> requests to both applications and requires identical responses:

<div class="uf-compare">
<div>

Java (Spring Boot)

```java
@RestController
public class HelloController {

    @GetMapping("/hello")
    public String hello(
            @RequestParam(defaultValue = "World")
            String name) {
        return "Hello, " + name + "!";
    }
}
```

</div>
<div>

Rust (spring-ultrafast runtime)

```rust
#[rest_controller]
pub struct HelloController;

#[rest_controller]
impl HelloController {
    #[get_mapping("/hello")]
    fn hello(
        &self,
        #[request_param(default_value = "World")]
        name: String,
    ) -> String {
        format!("Hello, {name}!")
    }
}
```

</div>
</div>

| Step | Spring on the JVM | spring-ultrafast |
|---|---|---|
| Find the controller | Component scan at startup reads `@RestController` through reflection | `#[rest_controller]` registers a component at compile time |
| Register the route | `RequestMappingHandlerMapping` inspects methods at startup and builds a `RequestMappingInfo` | The macro generates `impl Controller` whose `handler_methods()` returns a `HandlerMethod` with the `RequestMappingInfo` and an `invoke` closure |
| Match a request | `RequestMappingInfo` conditions, sorted by `compareTo` | A port of the same condition classes and ordering (`ultrafast-webmvc`, tested with Spring's own tests) |
| Bind `name` | `RequestParamMethodArgumentResolver` and the conversion service | Code generated for this parameter, with the same default and conversion rules |
| Call the method | `Method.invoke` through `InvocableHandlerMethod` | A direct call inside the generated closure |
| Write the body | `StringHttpMessageConverter` after content negotiation | The same negotiation over the registered codecs |

In the drop-in path the Java source on the left is the input, and the translator must produce the registration on the right. That annotation still has no registry entry today: the committed PetClinic check-only report lists `org.springframework.web.bind.annotation.GetMapping` among the unmapped symbols.

## Why it is faster, and where it is not {#performance}

**Startup.** A native binary does not load or verify classes, scan the classpath, or generate proxies. Its startup is mostly opening sockets and the database pool. The hand-ported PetClinic reaches its first HTTP 200 in <Fact k="bench.hand.rows.ultrafast.startup.median" ms /> ms, against <Fact k="bench.hand.rows.jvm.startup.median" ms /> ms for the JVM and <Fact k="bench.hand.rows.native.startup.median" ms /> ms for a GraalVM native image (medians of 3 repeats; see [Benchmarks](./benchmarks.md) for the conditions).

**Memory.** Rust structs have no object header and store fields inline. Memory is freed when its owner goes out of scope, so there is no GC headroom to reserve and no class-metadata area. The same run measured <Fact k="bench.hand.rows.ultrafast.rssIdle.median" /> MB idle RSS for the Rust port and <Fact k="bench.hand.rows.jvm.rssIdle.median" /> MB for the JVM. The gap narrows when application data dominates memory, as with large caches.

**Call path.** Dispatch, advice and transactions are plain function calls that the compiler can inline, not reflective calls through proxies and interceptor lists. JSON is written by `serde` code generated per type instead of serializers discovered at first use.

**Why throughput differs less.** Once HotSpot's JIT has warmed up, hot paths run as optimized machine code, and much of the remaining time in a typical request is spent in the database. Framework overhead measured in microseconds then changes little. Tight numeric or string loops reach similar speed on C2 and in Rust; the difference is warm-up time, not peak speed. The project's throughput measurements so far were taken on a busy host and are not used as a performance claim.

## Where translation stops {#limits}

Some Java programs decide their structure only while running. The translator does not guess in those cases: it rejects the construct at its source location, and the build fails. Examples:

- generating or loading classes at run time (`ClassLoader`, dynamic proxies, bytecode generation);
- arbitrary reflection over types the build cannot see;
- any external API with no mapping, and any language construct the lowering does not yet implement.

Every such diagnostic has the same shape, and the link opens a prefilled [unsupported API issue](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml):

```text
UF<code> unsupported <what> at <file>:<line>
https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&...
```

A real entry from the committed PetClinic report: `PetClinicRuntimeHints.java:36` uses `java.lang.ClassLoader`, which is reported as `UF0001`.

| Code | Raised by | Meaning |
|---|---|---|
| `UF0001` | `ultrafast-translate` | An external Java type, method, field or annotation has no mapping |
| `UF0002` | `ultrafast-translate` | A Java language construct cannot be lowered (for example a `native` method) |
| `UF0100` | `ultrafast-boot` | A Boot configuration setting is not supported |
| `UF0101` | `ultrafast-javac` | javac reported an attribution error |
| `UF0102` | `ultrafast-javac` | A Java tree could not be bound to a symbol |
| `UF0103` | `ultrafast-security-macros` | A `@PreAuthorize` SpEL expression is outside the supported subset |
| `UF0110` | `ultrafast-thymeleaf` | A Thymeleaf template construct is not supported |
| `UF0200` | `ultrafast-data-jpa` | A JPQL query is outside the supported grammar |
| `UF0201` | `ultrafast-data-jpa` | A derived repository query cannot be planned |
| `UF0300` | `ultrafast-jdbc` | An H2 SQL construct in an initialization script is not supported |

The rule behind the table: a build either preserves the observable Java and Spring behavior, or it stops. It never produces a binary that silently behaves differently, and it never asks you to rewrite the application.

<p class="uf-source">Sources: <code>docs/architecture.md</code>, <code>docs/dropin.md</code>, <code>docs/design/java-to-rust.md</code>, <code>docs/design/mapping-registry.md</code>, <code>docs/design/boot.md</code>, <code>crates/ultrafast-webmvc/DESIGN.md</code>, <code>crates/ultrafast-web-macros/src/lib.rs</code>, <code>difftest/java/hello-web</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
