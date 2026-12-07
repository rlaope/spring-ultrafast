<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
    <img src="docs/assets/banner-light.svg" width="760" alt="spring-ultrafast — the Spring leaf with a Rust gear rs badge">
  </picture>
</p>

<p align="center"><b>The Spring Framework programming model, re-implemented in Rust: same annotations, same container, no JVM.</b></p>

<p align="center">
  <a href="https://github.com/rlaope/spring-ultrafast/actions/workflows/ci.yml"><img src="https://github.com/rlaope/spring-ultrafast/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
  <a href="https://doc.rust-lang.org/edition-guide/rust-2024/index.html"><img src="https://img.shields.io/badge/Rust-2024%20edition-orange.svg?logo=rust" alt="Rust 2024 edition"></a>
  <img src="https://img.shields.io/badge/status-pre--alpha-red.svg" alt="status: pre-alpha">
  <a href="https://github.com/rlaope/spring-ultrafast/stargazers"><img src="https://img.shields.io/github/stars/rlaope/spring-ultrafast?style=social" alt="GitHub stars"></a>
</p>

> **Status: pre-alpha.** The workspace, CI and crate layout exist; the framework itself is being
> built module by module. Nothing here is ready for production, and there are no published
> benchmark numbers yet (see [Benchmarks](#benchmarks)).

## Contents

- [What is this?](#what-is-this)
- [Why Rust? Where the speed and memory come from](#why-rust-where-the-speed-and-memory-come-from)
- [Benchmarks](#benchmarks)
- [Looks like Spring](#looks-like-spring)
- [Module map](#module-map)
- [Compatibility ledger](#compatibility-ledger)
- [Roadmap](#roadmap)
- [For Java developers](#for-java-developers)
- [Spring ecosystem links](#spring-ecosystem-links)
- [FAQ](#faq)
- [Contributing](#contributing)
- [License](#license)
- [Trademarks](#trademarks)

## What is this?

spring-ultrafast is a re-implementation of the whole Spring Framework, all 22 modules of
Spring Framework 7, in Rust. The goal is not "a web framework inspired by Spring" but the
Spring programming model itself: components and services wired by an inversion-of-control
container, `@Configuration` classes with `@Bean` methods, profiles and `@Value` properties,
aspects, declarative transactions, `JdbcTemplate`, annotated MVC controllers, WebFlux,
WebSocket/STOMP, messaging, R2DBC, ORM and OXM support, and the test tooling around them.

A Spring developer should recognise every concept. Annotations become attribute macros with
the same names in `snake_case` (`@Service` → `#[service]`, `@GetMapping("/x")` →
`#[get_mapping("/x")]`, `@Transactional` → `#[transactional]`). The `ApplicationContext`,
bean scopes, lifecycle callbacks, application events, `Environment` and property sources,
`TransactionTemplate`, `RowMapper` and `@ExceptionHandler` keep their roles and, where it
makes sense in Rust, their names. Every public item documents the Spring type it stands for.

What changes is *when* the work happens. Spring does most of its wiring at startup: it scans
the classpath, reads annotations through reflection, builds bean definitions, resolves
dependencies, and generates CGLIB or JDK dynamic proxies for AOP and transactions. In
spring-ultrafast the same information is processed by procedural macros at compile time.
The bean graph, the advice chains and the request mappings are generated Rust code, checked
by the compiler and optimised by LLVM like any other code you write.

That has three consequences. Startup is a handful of constructor calls instead of a scan.
The per-call cost of AOP, transactions and request dispatch is ordinary, inlinable function
calls instead of reflective invocation through proxies. And a whole class of runtime
failures, such as a missing bean, two candidate beans without a `@Primary`, or a dependency
cycle, become compile errors where the macros can see them, or a startup error that names
the Spring exception you would have seen (`NoSuchBeanDefinitionException`,
`NoUniqueBeanDefinitionException`, `BeanCurrentlyInCreationException`).

Correctness is measured against Spring itself: Spring's own JUnit tests are ported to Rust
and tracked per module in a [compatibility ledger](#compatibility-ledger), and the
[spring-petclinic](https://github.com/spring-projects/spring-petclinic) sample is ported and
diffed request by request against the Java original.

## Why Rust? Where the speed and memory come from

Spring on a warmed-up JVM is fast. The gains this project aims for come from specific places,
and each is listed with where it does *not* help.

### Startup: classpath scanning and reflection vs a compile-time bean graph

```java
// Spring: at startup, scan packages, read annotations reflectively,
// build BeanDefinitions, resolve constructors, instantiate.
@SpringBootApplication
public class App {
    public static void main(String[] args) { SpringApplication.run(App.class, args); }
}
```

```rust
// spring-ultrafast: the macros emitted the bean graph at compile time;
// run() calls the constructors in dependency order.
#[ultrafast::application]
struct App;

#[tokio::main]
async fn main() -> ultrafast::Result<()> { App::run().await }
```

A JVM application pays for class loading, bytecode verification, annotation parsing and
reflection before it serves a request, then for JIT warm-up. A native binary has none of
these; its startup is dominated by opening sockets and database pools. Spring AOT and
GraalVM native image remove much of this cost too (see the [FAQ](#faq)).

### Per-call AOP: CGLIB proxy and interceptor chain vs inline generated code

```java
@Service
public class OrderService {
    @Transactional
    public void place(Order o) { ... }   // called through a CGLIB subclass proxy:
}                                        // proxy -> interceptor chain -> TransactionInterceptor -> target
```

```rust
#[service]
pub struct OrderService { repo: OrderRepository }

impl OrderService {
    #[transactional]
    pub async fn place(&self, o: Order) -> Result<()> { ... }  // the macro wraps the body in
}                                                             // begin/commit/rollback code
```

Spring's proxies route each advised call through `MethodInvocation` objects and an
interceptor list. The JIT handles this well when a call site sees one target type, but call
sites shared by many proxied beans become megamorphic, which blocks inlining. Generated code
has no proxy and no dynamic dispatch on that path; the advice is part of the function. When
the method body is a database round-trip, the proxy overhead is noise next to the I/O.

### Memory: object headers, GC headroom and Metaspace vs plain structs

Every Java object carries a header (12-16 bytes on 64-bit HotSpot), boxed values and
collections add more objects, and a tracing GC needs free heap headroom to run efficiently,
so a JVM service is usually sized well above its live data. Class metadata, JIT code caches
and reflection data live in Metaspace and the code cache on top of the heap. Rust structs
have no header, fields are laid out inline, memory is freed deterministically when owners go
out of scope, and there is no separate class-metadata area. Expect the largest difference in
resident memory for small and medium services; the difference shrinks when memory is
dominated by your own data (large caches, big result sets).

### JSON: Jackson reflection vs serde derive and zero-copy

```java
public record Owner(long id, String firstName, String lastName) {}
// Jackson discovers properties reflectively and caches serializers at first use.
```

```rust
#[derive(Serialize, Deserialize)]
pub struct Owner<'a> { id: i64, first_name: &'a str, last_name: &'a str }
// serde generates the (de)serializer at compile time; &str fields can borrow from the input.
```

Jackson is highly optimised after warm-up. serde starts at full speed, monomorphises the
code for each type and can deserialize strings without copying. The gain is real for
JSON-heavy endpoints and small next to database latency.

### Reactive: Reactor operator objects vs async state machines

A `Flux.map(...).filter(...).flatMap(...)` pipeline allocates an operator object per stage
and passes signals through `onNext`/`request(n)` calls at run time. A Rust `async fn` or
`Stream` combinator chain compiles into a single state machine whose size is known at
compile time, polled by tokio without per-stage allocation. Backpressure is built into
polling. Programs that spend most of their time waiting on the network gain little from this
beyond lower memory per connection.

### p99 latency: no GC pauses

Modern collectors (G1, ZGC, Shenandoah) keep pauses short, but allocation rate still drives
GC work, and that work competes with request threads and shows up in tail latency under
load. Rust has no collector, so there is no GC-driven tail. Tail latency still depends on
your locks, your database and the tokio scheduler.

### Compile-time errors for missing beans

```java
// Compiles. Fails at startup with NoSuchBeanDefinitionException.
@Service
public class InvoiceService {
    public InvoiceService(TaxCalculator calc) { ... }   // no TaxCalculator bean exists
}
```

```rust
#[service]
pub struct InvoiceService { calc: TaxCalculator }  // error: no bean of type `TaxCalculator`
                                                    //        (Spring: NoSuchBeanDefinitionException)
```

When the macros can see the whole graph, missing beans, ambiguous candidates and cycles stop
the build. Cases that depend on runtime state (profiles chosen at startup, conditional beans)
are reported at startup with the Spring exception name.

### Where the gains are small

- **Database-bound requests.** If a request spends 5 ms in PostgreSQL, framework overhead
  measured in microseconds does not change the outcome much. Throughput may still improve
  through lower memory per connection.
- **Warmed JIT hot loops.** Tight numeric or string loops reach similar speed on HotSpot C2
  and in Rust. The difference is warm-up time, not peak speed.
- **Developer tooling maturity.** The Spring ecosystem (Boot, Data, Security, Cloud) is far
  larger than this project. spring-ultrafast covers Spring *Framework*, not the ecosystem.

## Benchmarks

**No numbers are published yet.** Numbers will appear here only when they come from the
reproducible harness in `bench/`, with the raw results committed next to the charts.

The harness will compare four builds of the same application (the petclinic port):

| Contender | Description |
|---|---|
| Spring Boot on the JVM | the Java petclinic, default settings |
| Spring Boot, virtual threads | `spring.threads.virtual.enabled=true` |
| Spring Boot, GraalVM native image | AOT-processed native executable |
| spring-ultrafast | the Rust port in `apps/petclinic` |

Measured: time to first successful request (startup), resident memory (RSS) idle and under
load, requests per second, p99 latency, and image/binary size. Methodology, hardware and
commands will be documented with the results so anyone can re-run them.

## Looks like Spring

### `@RestController`

```java
@RestController
@RequestMapping("/owners")
public class OwnerController {
    private final OwnerRepository owners;

    public OwnerController(OwnerRepository owners) { this.owners = owners; }

    @GetMapping("/{id}")
    public Owner find(@PathVariable long id) {
        return owners.findById(id).orElseThrow();
    }
}
```

```rust
#[rest_controller]
#[request_mapping("/owners")]
pub struct OwnerController {
    owners: OwnerRepository,
}

impl OwnerController {
    #[get_mapping("/{id}")]
    pub async fn find(&self, #[path_variable] id: i64) -> Result<Json<Owner>> {
        Ok(Json(self.owners.find_by_id(id).await?.ok_or(NotFound)?))
    }
}
```

### `@Service` with constructor injection

```java
@Service
public class VisitService {
    private final VisitRepository visits;
    private final Clock clock;

    public VisitService(VisitRepository visits, Clock clock) {
        this.visits = visits;
        this.clock = clock;
    }
}
```

```rust
#[service]
pub struct VisitService {
    visits: VisitRepository, // injected by type, like a single-constructor Spring bean
    clock: Clock,
}
```

### `@Transactional`

```java
@Transactional(isolation = Isolation.SERIALIZABLE, rollbackFor = PaymentException.class)
public void transfer(long from, long to, BigDecimal amount) { ... }
```

```rust
#[transactional(isolation = "serializable", rollback_for = "PaymentError")]
pub async fn transfer(&self, from: i64, to: i64, amount: Decimal) -> Result<()> { ... }
```

### `@Value` and `@Profile`

```java
@Configuration
@Profile("dev")
public class DevConfig {
    @Value("${app.greeting:hello}")
    private String greeting;

    @Bean
    public Mailer mailer() { return new LoggingMailer(greeting); }
}
```

```rust
#[configuration]
#[profile("dev")]
pub struct DevConfig {
    #[value("${app.greeting:hello}")]
    greeting: String,
}

impl DevConfig {
    #[bean]
    fn mailer(&self) -> Mailer { Mailer::logging(&self.greeting) }
}
```

These snippets show the target API. Exact signatures are settled as each module lands.

## Module map

All 22 modules of Spring Framework 7 map to a crate, or are absorbed into another crate
because their job is done at compile time.

| Spring module | spring-ultrafast crate | Status |
|---|---|---|
| `spring-core` | `ultrafast-core` | planned |
| `spring-beans` | `ultrafast-beans` | planned |
| `spring-context` | `ultrafast-context` (+ `ultrafast-macros`) | planned |
| `spring-context-indexer` | absorbed into `ultrafast-macros`: build-time component registration is the default, so there is no index to generate | planned |
| `spring-context-support` | `ultrafast-context-support` | planned |
| `spring-expression` | `ultrafast-expression` | planned |
| `spring-instrument` | absorbed into the attribute macros: there is no JVM agent or load-time weaving; macros weave at compile time | planned |
| `spring-aop` | `ultrafast-aop` | planned |
| `spring-aspects` | `ultrafast-aspects` | planned |
| `spring-tx` | `ultrafast-tx` | planned |
| `spring-jdbc` | `ultrafast-jdbc` | planned |
| `spring-r2dbc` | `ultrafast-r2dbc` | planned |
| `spring-orm` | `ultrafast-orm` | planned |
| `spring-oxm` | `ultrafast-oxm` | planned |
| `spring-jms` | `ultrafast-jms` | planned |
| `spring-messaging` | `ultrafast-messaging` | planned |
| `spring-web` | `ultrafast-web` | planned |
| `spring-webmvc` | `ultrafast-webmvc` | planned |
| `spring-webflux` | `ultrafast-webflux` | planned |
| `spring-websocket` | `ultrafast-websocket` | planned |
| `spring-test` | `ultrafast-test` | planned |
| `spring-core-test` | `ultrafast-core-test` | planned |

The facade crate `ultrafast` re-exports every crate behind a cargo feature of the same short
name (`web`, `webmvc`, `tx`, `jdbc`, ...); the default feature is `context`.

## Compatibility ledger

Spring's own JUnit tests are the correctness oracle. For each module, tests from
`<module>/src/test/java` in the Spring Framework source are ported to Rust and named after
the original (`DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching`
becomes `default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`).
Every ported test is recorded in `compat/mapping/<spring-module>.toml`; tests that cannot
apply to Rust (pure reflection, class loading, Java serialization) are recorded as
`not-applicable` with a reason and counted separately, never as passed.

`cargo xtask compat` runs the ledgered tests and computes the table below.

| Spring module | Spring tests | Ported and passing | Not applicable |
|---|---:|---:|---:|
| _not yet computed_ | | | |

## Roadmap

1. **Foundation**: workspace, CI, crate skeletons, license, compatibility ledger tool.
2. **Core container**: DI (`core`, `beans`, `context`), `Environment` and property sources, SpEL.
3. **Web**: `spring-web` and Spring MVC on hyper, with a differential test against Java.
4. **AOP, transactions and JDBC**: compile-time advice, `#[transactional]`, `JdbcTemplate` on sqlx.
5. **Petclinic and benchmarks**: the petclinic port with request-by-request parity, and the benchmark harness.
6. **Reactive, WebSocket and messaging**: WebFlux, WebSocket/STOMP, `spring-messaging`.
7. **Data**: R2DBC, ORM, OXM and JMS.
8. **context-support**: caches, mail and scheduling integrations.
9. **Test tooling**: `spring-test` and `spring-core-test` equivalents.
10. **Tools**: `ultrafast migrate` (Java Spring project → Rust skeleton) and `ultrafast new` (project generator).

## For Java developers

**Start a project.** `ultrafast new my-service --deps web,jdbc,tx` will generate a Cargo
project with an `application.yml`, a hello controller and a test, like start.spring.io.

**Annotation mapping.**

| Spring | spring-ultrafast |
|---|---|
| `@Component`, `@Service`, `@Repository` | `#[component]`, `#[service]`, `#[repository]` |
| `@Configuration` + `@Bean` | `#[configuration]` + `#[bean]` |
| `@Autowired` / constructor injection | fields are injected by type; no annotation needed |
| `@Qualifier("x")`, `@Primary` | `#[qualifier("x")]`, `#[primary]` |
| `@Value("${key:default}")` | `#[value("${key:default}")]` |
| `@Profile("dev")` | `#[profile("dev")]` |
| `@RestController`, `@GetMapping("/x")` | `#[rest_controller]`, `#[get_mapping("/x")]` |
| `@Transactional` | `#[transactional]` |
| `@Cacheable("name")` | `#[cacheable("name")]` |
| `@Scheduled(fixedRate = 1000)` | `#[scheduled(fixed_rate_ms = 1000)]` |

**Configuration.** `application.yml` / `application.properties`, profile-specific files
(`application-dev.yml`), environment variables and command-line arguments are read with
Spring's precedence rules.

**Migration.** `ultrafast migrate` will read a Java Spring project and generate the matching
Rust skeleton: beans, controllers, configuration and mappings, with the parts that need a
human marked clearly. Because services talk HTTP, JDBC and messaging like before, you can
move one service at a time and keep the rest of the system on the JVM.

## Spring ecosystem links

- [spring.io](https://spring.io/)
- [Spring Framework on GitHub](https://github.com/spring-projects/spring-framework)
- [Spring Framework reference documentation](https://docs.spring.io/spring-framework/reference/)
- [Spring Framework Javadoc](https://docs.spring.io/spring-framework/docs/current/javadoc-api/)
- [Spring Boot](https://spring.io/projects/spring-boot)
- [Spring Data](https://spring.io/projects/spring-data)
- [Spring Security](https://spring.io/projects/spring-security)
- [Spring Cloud](https://spring.io/projects/spring-cloud)
- [spring-petclinic](https://github.com/spring-projects/spring-petclinic)
- [start.spring.io](https://start.spring.io/)
- [Spring guides](https://spring.io/guides)
- [Spring blog](https://spring.io/blog)

Rust:

- [rust-lang.org](https://www.rust-lang.org/)
- [The Rust Programming Language (the Book)](https://doc.rust-lang.org/book/)
- [tokio](https://tokio.rs/)
- [hyper](https://hyper.rs/)
- [serde](https://serde.rs/)
- [sqlx](https://github.com/launchbadge/sqlx)

## FAQ

**Can I run my existing Spring jar on it?**
No. spring-ultrafast is not a JVM and does not load bytecode. It offers the same programming
model in Rust, so your code has to be written (or migrated with `ultrafast migrate`) in Rust.
Everything that makes it fast depends on knowing the program at compile time, which a jar
loaded at run time cannot give.

**Is this affiliated with Spring, VMware or Broadcom?**
No. It is an independent community project. See [Trademarks](#trademarks).

**Why not just use GraalVM native image?**
GraalVM native image with Spring AOT is a good option and solves much of the startup and
memory problem for existing Java code. It keeps Java semantics and the Java ecosystem, which
is a big advantage. Its costs are long build times, reachability metadata for reflection and
proxies, and a garbage collector that is still present at run time. spring-ultrafast gives up
Java compatibility to get compile-time checking of the whole bean graph, no GC, and Rust's
memory layout. Which trade-off is better depends on your team and codebase; the benchmark
harness will compare both.

**What is the license?**
Apache License 2.0, the same as Spring Framework. See [License](#license).

## Contributing

Contributions are welcome. The most valuable contribution is a ported Spring test that
passes. Read [CONTRIBUTING.md](CONTRIBUTING.md) for how to port a test into the
compatibility ledger and for the commit conventions (Conventional Commits, signed off with
`git commit -s`).

## License

Licensed under the [Apache License, Version 2.0](LICENSE). spring-ultrafast is a derived work
of the Spring Framework (Apache-2.0); attribution and modification notes are in
[NOTICE](NOTICE).

## Trademarks

Spring and the Spring logo are trademarks of Broadcom Inc. and/or its subsidiaries. Rust and
the Rust logo are trademarks of the Rust Foundation. This project is not affiliated with or
endorsed by either.

The project mark combines the Spring leaf with the Rust gear from
[rust-lang/rust-artwork](https://github.com/rust-lang/rust-artwork), © the Rust Foundation,
used under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) and modified (combined
with the Spring leaf into one mark).
