<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
    <img src="docs/assets/banner-light.svg" width="760" alt="spring-ultrafast — the Spring leaf with a Rust gear rs badge">
  </picture>
</p>

<p align="center"><b>The goal: turn an unchanged Spring Boot app into a native Rust binary by swapping one build plugin line.</b></p>

<p align="center">
  <a href="https://github.com/rlaope/spring-ultrafast/actions/workflows/ci.yml"><img src="https://github.com/rlaope/spring-ultrafast/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
  <a href="https://doc.rust-lang.org/edition-guide/rust-2024/index.html"><img src="https://img.shields.io/badge/Rust-2024%20edition-orange.svg?logo=rust" alt="Rust 2024 edition"></a>
  <img src="https://img.shields.io/badge/status-pre--alpha-red.svg" alt="status: pre-alpha">
  <a href="https://github.com/rlaope/spring-ultrafast"><img src="https://img.shields.io/github/stars/rlaope/spring-ultrafast?style=social" alt="GitHub stars"></a>
</p>

<p align="center"><b>Documentation:</b> <a href="https://rlaope.github.io/spring-ultrafast/">rlaope.github.io/spring-ultrafast</a> (English, 简体中文, 한국어, 日本語)</p>

## The one-line swap

```diff
# Maven plugin coordinates (then ./mvnw package)
- org.springframework.boot:spring-boot-maven-plugin
+ io.github.rlaope:ultrafast-maven-plugin:0.0.1

# Gradle plugin declaration (then ./gradlew build)
- id 'org.springframework.boot' version '4.1.2'
+ id 'io.github.rlaope.ultrafast' version '4.1.2'
```

The drop-in builds keep the Java sources and resources unchanged and produce a native
Rust executable. These are the intended registry coordinates, **not published packages**;
see [Getting started](#getting-started) for the working checkout installation. Unsupported
constructs fail the build rather than producing a binary that silently differs. The `UF`
diagnostic names the library and original `file:line` and links to a prefilled issue.

**Status: pre-alpha; not for production use.** In the [hosted Linux Drop-in run](https://github.com/rlaope/spring-ultrafast/actions/runs/48415804635),
unchanged PetClinic via Maven matched the JVM on **92/92** cases; unchanged RealWorld
via Gradle matched on **31/31** Newman and **78/78** additional HTTP cases.
The [first weekly corpus baseline](corpus/dashboard.md) recorded **7/30** apps passing
native check and **3** HTTP smoke matches. A native check is not a passing application run.

Single paired local macOS measurements from the translated drop-in runs (native executable
vs. JVM JAR, HTTP-ready startup, and RSS; not benchmark averages):

| App | Native size / startup / RSS | JVM size / startup / RSS |
|---|---:|---:|
| [PetClinic](difftest/petclinic/README.md) | 42,873,648 bytes / 2,038.0 ms / 27,248 KiB | 66,871,051 bytes / 3,128.5 ms / 547,344 KiB |
| [RealWorld](difftest/realworld/README.md) | 46,930,272 bytes / 669 ms / 25,056 KiB | 58,291,805 bytes / 2,433 ms / 805,392 KiB |

The [benchmarks below](#benchmarks) measure the separate hand-written PetClinic port.
The runtime's [compatibility ledger](#compatibility-ledger) records which upstream
Spring tests were ported; it is not a measure of drop-in application coverage.

## Contents

- [The one-line swap](#the-one-line-swap)
- [What is this?](#what-is-this)
- [Getting started](#getting-started)
- [Benchmarks](#benchmarks)
- [Looks like Spring](#looks-like-spring)
- [Why Rust? Where the speed and memory come from](#why-rust-where-the-speed-and-memory-come-from)
- [Module map](#module-map)
- [Compatibility ledger](#compatibility-ledger)
- [Roadmap](#roadmap)
- [For Java developers](#for-java-developers)
- [Documentation](#documentation)
- [Spring ecosystem links](#spring-ecosystem-links)
- [FAQ](#faq)
- [Contributing](#contributing)
- [License](#license)
- [Trademarks](#trademarks)

## What is this?

The native build needs a runtime that preserves Spring behavior. spring-ultrafast
re-implements Spring Framework 7 in Rust: components and services wired by an
inversion-of-control container, `@Configuration` classes with `@Bean` methods, profiles and
`@Value` properties, aspects, declarative transactions, `JdbcTemplate`, annotated MVC
controllers, WebFlux, WebSocket/STOMP, messaging, R2DBC, OXM and JMS. This runtime is the
foundation for the drop-in build, not the limit of the project.

A Spring developer should recognise every concept. Annotations become attribute macros with
the same names in `snake_case` (`@Service` → `#[service]`, `@GetMapping("/x")` →
`#[get_mapping("/x")]`, `@Transactional` → `#[transactional]`). The `ApplicationContext`,
bean scopes, lifecycle callbacks, application events, `Environment` and property sources,
`TransactionTemplate`, `RowMapper` and `@ExceptionHandler` keep their roles. Where it makes
sense in Rust, they keep their names too. Every public item documents the Spring type it
stands for.

What changes is *when* the work happens. Spring does most of its wiring at startup. It scans
the classpath, reads annotations through reflection, builds bean definitions, resolves
dependencies, and generates CGLIB or JDK dynamic proxies for AOP and transactions. In
spring-ultrafast, procedural macros process the same information at compile time. The bean
graph, the advice and the request mappings become generated Rust code. The compiler checks
that code and LLVM optimises it like any other code you write.

That has three consequences:

- **Startup** is a handful of constructor calls instead of a scan.
- **Per call**, AOP, transactions and request dispatch are plain function calls that can be
  inlined, not reflective invocations through proxies.
- **Errors arrive earlier.** A missing bean, two candidate beans without a `@Primary`, or a
  dependency cycle is a compile error when the macros can see it. Otherwise it is a startup
  error that names the Spring exception you would have seen (`NoSuchBeanDefinitionException`,
  `NoUniqueBeanDefinitionException`, `BeanCurrentlyInCreationException`).

Correctness is measured against Spring itself in two ways. First, Spring's own JUnit tests
are ported to Rust and tracked per module in a [compatibility ledger](#compatibility-ledger).
Second, [spring-petclinic](https://github.com/spring-projects/spring-petclinic) is ported to
[`apps/petclinic`](apps/petclinic) and compared request by request against the Java original
([`difftest/petclinic/run.sh`](difftest/petclinic/README.md): 92 cases, 0 differences; it runs
locally, not in CI).

## Getting started

Install from the checkout for now. You need a Rust toolchain (1.88 or newer),
a JDK for Java builds (JDK 26 was used for the drop-in runs), and PostgreSQL for
the database examples.

```sh
git clone https://github.com/rlaope/spring-ultrafast
cd spring-ultrafast
cargo build --locked -p ultrafast-cli
export ULTRAFAST="$PWD/target/debug/ultrafast"
```

- **Maven:** install the [plugin](plugins/maven/README.md) locally with
  `jvm/starter/mvnw -f plugins/maven/pom.xml install`. Make the coordinate swap above
  in the application and run `./mvnw package` where a compatible execution is already
  bound, as in PetClinic. A bare plugin declaration does not bind a Maven goal;
  use the explicit `package` goal as described in the plugin guide in that case.
- **Gradle:** make the plugin ID swap above, then run
  `./gradlew --include-build /absolute/path/to/spring-ultrafast/plugins/gradle build`
  in the application. See the [Gradle plugin guide](plugins/gradle/README.md).
- **JVM starter (no native app build):** add `io.github.rlaope:ultrafast-spring-boot-starter`
  as one dependency instead, keeping the original Spring Boot plugin. Follow the
  [starter's local installation](jvm/starter/README.md#install-and-use) to build for the
  target host. The app still runs on the JVM; the Rust library supplies the HTTP listener.

The Rust runtime and these hand-written examples also run directly from the checkout.

**A REST app.** [`examples/hello-web`](examples/hello-web/src/main.rs) has controllers,
validation, a `@RestControllerAdvice`, an interceptor and static files. It is the Rust side
of a differential test against a Spring Boot 4 app with the same controllers
([`difftest/run-hello.sh`](difftest/run-hello.sh), 51 cases).

```sh
cargo run -p hello-web -- --server.port=8080
curl 'localhost:8080/hello?name=Spring'   # Hello, Spring!
curl localhost:8080/greet/Rust            # {"greeting":"Hello, Rust!","length":4}
curl localhost:8080/users/9               # {"detail":"User 9 does not exist","status":404,"title":"User not found","userId":9}
```

**PetClinic.** [`apps/petclinic`](apps/petclinic) is the Spring PetClinic on
spring-ultrafast. It has the same routes, templates (converted from Thymeleaf to minijinja),
validation messages, schema and data, and it loads the schema at startup.

```sh
# Any PostgreSQL database. Without the flags it uses $DATABASE_URL, then the local `ultrafast` database.
cargo run --release -p petclinic -- \
  --spring.datasource.url=jdbc:postgresql://localhost:5432/petclinic \
  --spring.datasource.username=petclinic --spring.datasource.password=petclinic
# open http://localhost:8080
```

More examples. Each explains itself in its source header:

| example | shows |
|---|---|
| [`examples/hello-di`](examples/hello-di/src/main.rs) | `@Configuration`/`@Bean`, `@Repository`, `@Service`, `@PostConstruct`/`@PreDestroy` |
| [`examples/hello-config`](examples/hello-config/src/main.rs) | `application.yml` and profiles, `@Value`, `@ConfigurationProperties`, `@EventListener` |
| [`examples/tx-demo`](examples/tx-demo/src/lib.rs) | `@Transactional` on PostgreSQL: rollback on error and on panic, `REQUIRES_NEW`, `NESTED` |
| [`examples/reactive`](examples/reactive) | WebFlux: SSE, streaming JSON and NDJSON, router functions, `WebFilter` |
| [`examples/chat`](examples/chat/src/main.rs) | WebSocket and STOMP: `@MessageMapping`, `@SendTo`, `SimpMessagingTemplate` |

`cargo test --workspace` runs everything. It needs PostgreSQL at `DATABASE_URL` (default
`postgres://ultrafast:ultrafast@localhost:5432/ultrafast`).

## Benchmarks

Four builds of the same application were measured on one machine (Apple M4 Pro, 14 cores,
48 GiB RAM), 3 repeats each. The Rust build is the hand-written port; these are not
measurements of the planned drop-in plugin. Every number in this section is copied from
[`bench/results/2026-12-08-apple-m4-pro-14c.md`](bench/results/2026-12-08-apple-m4-pro-14c.md).
`bench/report.py` generates that summary from the raw
[`2026-12-08-apple-m4-pro-14c.json`](bench/results/2026-12-08-apple-m4-pro-14c.json). The
method and the caveats are in [`docs/benchmarks.md`](docs/benchmarks.md).

- **Spring Boot JVM**: the unmodified Java PetClinic (Spring Boot 4.2) on OpenJDK 26, JVM defaults.
- **JVM + virtual threads**: the same jar with `spring.threads.virtual.enabled=true`, also on OpenJDK 26.
- **GraalVM native**: the same sources compiled to a native image with GraalVM CE for JDK 25.
- **spring-ultrafast**: [`apps/petclinic`](apps/petclinic), built with `cargo build --release`.

| median of 3 repeats | Spring Boot JVM | JVM + virtual threads | GraalVM native | spring-ultrafast |
|---|---:|---:|---:|---:|
| Startup to first HTTP 200 (ms) | [3,358][r] | [2,969][r] | [187][r] | [31.81][r] |
| Memory (RSS) idle after startup (MB) | [509.1][r] | [377.1][r] | [150.3][r] | [12.4][r] |
| Memory (RSS) after load (MB) | [835.8][r] | [734.3][r] | [301.2][r] | [25.9][r] |
| Deployable artifact (MB) | [66.9][t] (jar) | [66.9][t] (jar) | [159.9][t] (executable) | [12.2][t] (executable) + [2.2][t] `static/` on disk |

[r]: bench/results/2026-12-08-apple-m4-pro-14c.md#results-median-of-repeats
[t]: bench/results/2026-12-08-apple-m4-pro-14c.md#targets

<p align="center">
  <img src="bench/results/2026-12-08-apple-m4-pro-14c-startup.svg" width="820" alt="Startup to first HTTP 200, median of 3 repeats: JVM 3,358 ms, JVM + VT 2,969 ms, GraalVM native 187 ms, spring-ultrafast 31.81 ms">
  <img src="bench/results/2026-12-08-apple-m4-pro-14c-rss-idle.svg" width="820" alt="RSS idle after startup: JVM 509.1 MB, JVM + VT 377.1 MB, GraalVM native 150.3 MB, spring-ultrafast 12.4 MB">
  <img src="bench/results/2026-12-08-apple-m4-pro-14c-rss-after-load.svg" width="820" alt="RSS after load: JVM 835.8 MB, JVM + VT 734.3 MB, GraalVM native 301.2 MB, spring-ultrafast 25.9 MB">
  <img src="bench/results/2026-12-08-apple-m4-pro-14c-artifact-size.svg" width="820" alt="Deployable artifact size: jar 66.9 MB, GraalVM native executable 159.9 MB, Rust executable 12.2 MB">
</p>

Read these with the caveats:

- **Spread between repeats.** Startup varied by 12-19 % across the three repeats on every
  target. JVM memory varied by up to 52 %. The summary flags each such value with ⚠ and
  lists the per-repeat values. The comparison holds because the targets differ by an order
  of magnitude or more; the exact digits do not.
- **Static files.** The Rust executable embeds its templates and serves `static/` (2.2 MB)
  from disk. The jar and the native image embed their static files.
- **Different JDKs.** The native image is built with GraalVM's JDK 25. The two JVM targets
  run on OpenJDK 26.
- **Probe overhead.** Startup includes the probe (one process spawn, 2 ms polling). It is the
  same for every target.

<details>
<summary><b>Throughput and latency: measured on a busy machine, not a performance claim</b></summary>

The run also recorded requests per second and p50/p99 latency for `GET /vets` (JSON),
`GET /owners?lastName=` (HTML from the database) and `GET /` (HTML, no database). **These
numbers are not reliable.**

- Another build session was compiling on the same machine during the run. The load
  averages the JSON records before the measurement phases range from 6.14 to 22.81 on 14 cores,
  and 7 of the 24 phases started without the host ever becoming quiet.
- Almost every throughput and latency value varies by more than 5 % across the repeats. Some
  vary by more than 1000 %.
- The load generator ran on the same machine as the server.

`GET /vets` is not like-for-like either. The Java PetClinic caches it with
`@Cacheable("vets")`, so Java serves it from memory. The Rust port has no cache wired in yet
and queries PostgreSQL on every request.

The full tables, the per-repeat values and the noise log are in
[the generated summary](bench/results/2026-12-08-apple-m4-pro-14c.md). Throughput will be
re-measured on an idle machine before it is quoted anywhere.

</details>

## Looks like Spring

Every Rust snippet below is copied line for line from an example in this repository. CI
builds and tests those examples on every push. Above each snippet are the file and line
numbers; `// ...` marks lines that are left out.

### `@RestController`, `@Valid`, `@PathVariable`

The Java side is [`difftest/java/hello-web`](difftest/java/hello-web/src/main/java/hello/UserController.java),
a Spring Boot 4 app. The Rust side is [`examples/hello-web`](examples/hello-web/src/main.rs).
`difftest/run-hello.sh` sends the same requests to both and compares the responses.

<sub>[`difftest/java/hello-web/src/main/java/hello/UserController.java`](difftest/java/hello-web/src/main/java/hello/UserController.java) lines 23-61</sub>

```java
@RestController
@RequestMapping("/users")
public class UserController {

    public record NewUser(@NotBlank @Size(max = 20) String name, @NotBlank @Email String email,
            @Min(0) @Max(150) int age) {
    }

    public record User(long id, String name, String email, int age) {
    }

    private final AtomicLong ids = new AtomicLong(1);

    private final Map<Long, User> users = new ConcurrentHashMap<>();

    public UserController() {
        this.users.put(1L, new User(1, "alice", "alice@example.com", 30));
    }

    /** JSON body with bean validation; 201 with a Location header. */
    @PostMapping
    public ResponseEntity<User> create(@Valid @RequestBody NewUser body) {
        long id = this.ids.incrementAndGet();
        User user = new User(id, body.name(), body.email(), body.age());
        this.users.put(id, user);
        return ResponseEntity.created(URI.create("/users/" + id)).body(user);
    }

    /** Path variable converted to a number; unknown ids go to the advice's handler (404). */
    @GetMapping("/{id}")
    public User get(@PathVariable long id) {
        User user = this.users.get(id);
        if (user == null) {
            throw new UserNotFoundException(id);
        }
        return user;
    }

}
```

<sub>[`examples/hello-web/src/main.rs`](examples/hello-web/src/main.rs) lines 114-155, 209-219</sub>

```rust
/// Spring: `UserController` (`@RequestMapping("/users")`).
#[rest_controller]
#[request_mapping("/users")]
pub struct UserController {
    #[default(AtomicI64::new(1))]
    ids: AtomicI64,
    #[default(RwLock::new(HashMap::from([(1, User { id: 1, name: "alice".into(), email: "alice@example.com".into(), age: 30 })])))]
    users: RwLock<HashMap<i64, User>>,
}

#[rest_controller]
impl UserController {
    /// JSON body with validation; 201 with a `Location` header.
    #[post_mapping]
    fn create(
        &self,
        #[valid]
        #[request_body]
        body: NewUser,
    ) -> ResponseEntity<User> {
        let id = self.ids.fetch_add(1, Ordering::SeqCst) + 1;
        let user = User {
            id,
            name: body.name,
            email: body.email,
            age: body.age,
        };
        self.users.write().expect("lock").insert(id, user.clone());
        ResponseEntity::created(&format!("/users/{id}")).body(user)
    }

    /// Path variable converted to a number; unknown ids go to the advice (404).
    #[get_mapping("/{id}")]
    fn get(&self, #[path_variable] id: i64) -> Result<User, UserNotFound> {
        self.users
            .read()
            .expect("lock")
            .get(&id)
            .cloned()
            .ok_or(UserNotFound(id))
    }
}
// ...
/// Spring Boot: `HelloWebApplication`.
#[application]
pub struct HelloWebApplication;

#[tokio::main]
async fn main() {
    if let Err(e) = ultrafast::context::run::<HelloWebApplication>().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
```

### `@Service` with constructor injection

```java
@Service
public class GreetingService {
    private final UserRepository repository;
    private final Greeting greeting;

    public GreetingService(UserRepository repository, Greeting greeting) {
        this.repository = repository;
        this.greeting = greeting;
    }
}
```

<sub>[`examples/hello-di/src/main.rs`](examples/hello-di/src/main.rs) lines 42-55</sub>

```rust
/// Spring: `@Service` with two constructor-injected dependencies.
#[service]
pub struct GreetingService {
    repository: Arc<UserRepository>,
    greeting: Arc<Greeting>,
}

impl GreetingService {
    pub fn greet(&self, id: u32) -> String {
        self.greeting
            .template
            .replace("{}", self.repository.find_name(id))
    }
}
```

There is no `@Autowired`. Every `Arc<T>` field is injected by type. `Option<Arc<T>>`,
`Vec<Arc<T>>`, `Arc<dyn Trait>` and `ObjectProvider<T>` work too, and `#[qualifier("x")]`
and `#[primary]` pick between candidates.

### `@Transactional`

```java
@Configuration
public class DataConfig {
    @Bean
    public PlatformTransactionManager transactionManager(DataSource dataSource) {
        return new DataSourceTransactionManager(dataSource);
    }
}

@Service
public class AccountService {
    @Transactional
    public void transfer(long from, long to, long amount) { ... }

    @Transactional(propagation = Propagation.REQUIRES_NEW)
    public void audit(String message) { ... }
}
```

<sub>[`examples/tx-demo/src/lib.rs`](examples/tx-demo/src/lib.rs) lines 65-93, 125-153, 168-179, 216</sub>

```rust
/// Spring: `@Configuration` with the data-access `@Bean`s Spring Boot would auto-configure.
#[configuration]
pub struct DataConfig;

#[configuration]
impl DataConfig {
    #[bean]
    fn data_source(&self, env: Arc<StandardEnvironment>) -> Result<DataSource, DataAccessError> {
        DataSource::from_environment(&env)
    }

    #[bean("transactionManager", provides(dyn PlatformTransactionManager))]
    fn transaction_manager(&self, data_source: Arc<DataSource>) -> DataSourceTransactionManager {
        DataSourceTransactionManager::new((*data_source).clone())
    }

    #[bean]
    fn jdbc_template(&self, data_source: Arc<DataSource>) -> JdbcTemplate {
        JdbcTemplate::new((*data_source).clone())
    }
}

/// Spring: `@Service` with `@Transactional` methods.
#[service]
pub struct AccountService {
    jdbc: Arc<JdbcTemplate>,
}

impl AccountService {
    // ...
    /// Moves money; an `Err` rolls back both updates.
    #[transactional]
    pub async fn transfer(&self, from: i64, to: i64, amount: i64) -> Result<(), BankError> {
        self.jdbc
            .update(
                "update account set balance = balance - ? where id = ?",
                &args![amount, from],
            )
            .await?;
        self.jdbc
            .update(
                "update account set balance = balance + ? where id = ?",
                &args![amount, to],
            )
            .await?;
        self.audit(&format!("transfer {amount} from {from} to {to}"))
            .await?;
        let balance: i64 = self
            .jdbc
            .query_for_value("select balance from account where id = ?", &args![from])
            .await?;
        if balance < 0 {
            return Err(BankError::InsufficientFunds {
                account: from,
                balance,
            });
        }
        Ok(())
    }
    // ...
    /// Spring: `@Transactional(propagation = REQUIRES_NEW)`: the audit entry commits on its
    /// own, even when the caller's transaction rolls back.
    #[transactional(propagation = "REQUIRES_NEW")]
    pub async fn audit(&self, message: &str) -> Result<(), BankError> {
        self.jdbc
            .update(
                "insert into audit_log (message) values (?)",
                &args![message],
            )
            .await?;
        Ok(())
    }
    // ...
}
```

`#[transactional]` goes on an `async fn`, or on an `impl` block of them. It supports all 7
propagation modes, `isolation = "SERIALIZABLE"`, `read_only`, `timeout`, `rollback_for(..)`
and `no_rollback_for(..)`. By default any `Err` rolls back, and so does a panic.

Spring Boot would auto-configure the `DataSource` and the transaction manager. Here the app
declares them as `#[bean]`s. The transaction manager is any bean that
`provides(dyn PlatformTransactionManager)`.

The macro rewrites the method body instead of using a proxy. So `self.audit(..)`, called from
`transfer`, is transactional too. Spring's proxy mode would skip the advice on that
self-invocation.

### `@Value` and `@Profile`

```java
@Service
public class ServerInfo {
    @Value("${server.port}") private int port;
    @Value("${app.motto:keep it simple}") private String motto;
}

@Component @Profile("dev")  public class DevTools {}
@Component @Profile("!dev") public class ProdHardening {}
```

<sub>[`examples/hello-config/src/main.rs`](examples/hello-config/src/main.rs) lines 31-48</sub>

```rust
/// Spring: `@Service` with `@Value` fields.
#[service]
pub struct ServerInfo {
    #[value("${server.port}")]
    port: u16,
    #[value("${app.motto:keep it simple}")]
    motto: String,
}

/// Spring: a `@Profile("dev")` component, only registered when `dev` is active.
#[component]
#[ultrafast::profile("dev")]
pub struct DevTools;

/// Spring: a `@Profile("!dev")` component.
#[component]
#[ultrafast::profile("!dev")]
pub struct ProdHardening;
```

The values come from `application.yml`, `application-dev.yml`, environment variables
(`SERVER_PORT`) and `--server.port=..` arguments, with Spring Boot's precedence. Activate a
profile with `--spring.profiles.active=dev` or `ULTRAFAST_PROFILES_ACTIVE=dev`.

## Why Rust? Where the speed and memory come from

Spring on a warmed-up JVM is fast. The gains here come from specific places. Each section
also says where they do *not* help.

### Startup: classpath scanning and reflection vs a compile-time bean graph

A JVM application has to load classes, verify bytecode, parse annotations and run
reflection before it serves a request, and then its JIT has to warm up. A native binary
skips all of that. Its startup is mostly opening sockets and the database pool. In
[`examples/hello-web`](examples/hello-web/src/main.rs) above, `main` is one call,
`ultrafast::context::run::<HelloWebApplication>().await`. That call builds the
`Environment`, runs the constructors in dependency order and starts the server.

Spring AOT and GraalVM native image remove much of the JVM's startup cost too. The
[benchmark](#benchmarks) measures both.

### Per-call AOP: CGLIB proxy and interceptor chain vs inline generated code

Spring's proxies route each advised call through `MethodInvocation` objects and an
interceptor list. The JIT handles this well when a call site sees one target type. A call
site shared by many proxied beans becomes megamorphic, and that blocks inlining.

spring-ultrafast has no proxy. `#[transactional]`, `#[cacheable]` and `#[advised]` (for
`#[aspect]` advice) rewrite the method body at compile time, so the advice is part of the
function. When the method body is a database round trip, though, the proxy overhead is noise
next to the I/O.

### Memory: object headers, GC headroom and Metaspace vs plain structs

On 64-bit HotSpot, every Java object carries a 12-16 byte header, and boxed values and
collections add more objects. A tracing GC needs free heap to run efficiently, so a JVM
service is usually sized well above its live data. Class metadata, JIT code and reflection
data sit on top of the heap.

Rust structs have no header and lay their fields out inline. Memory is freed as soon as its
owner goes out of scope, and there is no class-metadata area. The difference is largest for
small and medium services (see the PetClinic numbers [above](#benchmarks)). It shrinks when
your own data dominates memory, as with large caches or big result sets.

### JSON: Jackson reflection vs serde derive

Jackson discovers properties reflectively and caches serializers at first use. serde
generates the (de)serializer for each type at compile time. The PetClinic `GET /vets`
response is written from a plain struct whose field names and order match Jackson's output:

<sub>[`apps/petclinic/src/model.rs`](apps/petclinic/src/model.rs) lines 176-193</sub>

```rust
/// Spring PetClinic: `vet.Vet` as Jackson writes it for `GET /vets`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vet {
    /// `Person.firstName`.
    pub first_name: String,
    /// Primary key.
    pub id: i32,
    /// `Person.lastName`.
    pub last_name: String,
    /// `BaseEntity#isNew`.
    #[serde(rename = "new")]
    pub is_new: bool,
    /// `Vet#getNrOfSpecialties`.
    pub nr_of_specialties: usize,
    /// `Vet#getSpecialties` (sorted by name).
    pub specialties: Vec<Specialty>,
}
```

Jackson is highly optimised after warm-up. The gain is real for JSON-heavy endpoints, and
small next to database latency.

### Reactive: Reactor operator objects vs async state machines

A `Flux.map(...).filter(...).flatMap(...)` pipeline allocates an operator object per stage
and passes signals through `onNext`/`request(n)` calls at run time. A Rust `async fn` or
`Stream` combinator chain compiles into one state machine whose size is known at compile
time, and tokio polls it without allocating per stage.

Backpressure comes from polling: in `ultrafast-webflux`, hyper pulls the next item only when
the socket can take it. A program that spends most of its time waiting on the network gains
little here beyond lower memory per connection.

### p99 latency: no GC pauses

Modern collectors (G1, ZGC, Shenandoah) keep pauses short. Allocation rate still drives GC
work, though, and that work competes with request threads and shows up in tail latency under
load. Rust has no collector, so there is no GC-driven tail. Tail latency still depends on
your locks, your database and the tokio scheduler. This project has not yet published a p99
measurement it trusts (see the [benchmark caveats](#benchmarks)).

### Compile-time errors for missing beans

```java
// Compiles. Fails at startup with NoSuchBeanDefinitionException.
@Service
public class OrderService {
    public OrderService(PaymentGateway gateway) { ... }   // no PaymentGateway bean exists
}
```

<sub>[`crates/ultrafast-macros/tests/ui/missing_bean.rs`](crates/ultrafast-macros/tests/ui/missing_bean.rs) lines 2-16: a `trybuild` compile-fail test that CI runs</sub>

```rust
use std::sync::Arc;

use ultrafast_macros::{application, service};

pub struct PaymentGateway;

#[service]
pub struct OrderService {
    pub gateway: Arc<PaymentGateway>,
}

#[application]
pub struct App;

fn main() {}
```

```text
error: NoSuchBeanDefinitionException: field `gateway` of `OrderService` in $DIR/tests/ui/missing_bean.rs requires a bean of type `PaymentGateway`, but no #[component]/#[bean] in this crate provides one
```

`#[application]` reads the crate's module tree at compile time. It stops the build for a
missing bean, for ambiguous candidates, and for a dependency cycle, and prints the cycle's
path (for example `a (A) -> b (B) -> a (A)`). Some things the macro can't see from one crate:
beans from other crates, and profiles chosen at startup. Those are checked when the context
starts, and the error names the Spring exception.

### Where the gains are small

- **Database-bound requests.** If a request spends 5 ms in PostgreSQL, framework overhead
  measured in microseconds barely changes the outcome. Lower memory per connection can still
  help.
- **Warmed JIT hot loops.** Tight numeric or string loops reach similar speed on HotSpot C2
  and in Rust. The difference is warm-up time, not peak speed.
- **Ecosystem.** The existing module map covers Spring *Framework*. The drop-in roadmap
  adds Spring Boot, Data JPA, Security, and other APIs used by real applications.

## Module map

Each of the 22 modules of Spring Framework 7 maps to a crate, or is absorbed into the macros
because its job moves to compile time.

- **partial**: the module works and has tests and examples. Known gaps are listed in
  [`docs/compat/`](docs/compat/). No module passes all of Spring's applicable tests yet.
- **absorbed**: the module's job moves to compile time.

| Spring module | spring-ultrafast crate | Status | What works today |
|---|---|---|---|
| `spring-core` | `ultrafast-core` | partial | type keys, `OrderComparator`, `ConversionService`, resources, `Environment`, property sources, placeholders, profiles |
| `spring-beans` | `ultrafast-beans` | partial | `DefaultListableBeanFactory`: primary/fallback/priority resolution, scopes, aliases, lifecycle, post processors, `ObjectProvider` |
| `spring-context` | `ultrafast-context` + `ultrafast-macros` | partial | `ApplicationContext`, stereotypes, `@Configuration`/`@Bean`, `@Value`, `@Profile`, `@ConfigurationProperties`, events, `SmartLifecycle`, compile-time graph check |
| `spring-context-indexer` | absorbed into `ultrafast-macros` | absorbed | build-time registration is the default, so there is no index to generate |
| `spring-context-support` | `ultrafast-context-support` | partial | `@Cacheable`/`@CachePut`/`@CacheEvict` on moka, `@Scheduled` (fixed rate, fixed delay, cron), `@Async`, SMTP mail |
| `spring-expression` | `ultrafast-expression` | partial | SpEL parser and evaluator: operators, selection and projection, templates, `T(..)` and `@bean` through registries |
| `spring-instrument` | absorbed into the attribute macros | absorbed | no JVM agent or load-time weaving; the macros weave at compile time |
| `spring-aop` | `ultrafast-aop` | partial | `#[aspect]` with before/after/around advice, AspectJ-style pointcuts, compile-time weaving (aspects of the same crate only) |
| `spring-aspects` | `ultrafast-aspects` | partial | `AnnotationTransactionAspect` (`#[transactional]` weaving) |
| `spring-tx` | `ultrafast-tx` | partial | `PlatformTransactionManager` engine, 7 propagation modes, rollback rules, `TransactionTemplate`, synchronizations |
| `spring-jdbc` | `ultrafast-jdbc` | partial | `JdbcTemplate`, `NamedParameterJdbcTemplate`, `SimpleJdbcInsert`, `DataSourceTransactionManager`, SQLSTATE translation (PostgreSQL through sqlx) |
| `spring-r2dbc` | `ultrafast-r2dbc` | partial | `DatabaseClient`, bind markers, named parameters, `R2dbcTransactionManager` |
| `spring-orm` | `ultrafast-orm` | partial | PostgreSQL entity and repository macros, CRUD, derived and named queries, paging, explicit relationship loading; no JPA provider or lazy proxies |
| `spring-oxm` | `ultrafast-oxm` | partial | `Marshaller`/`Unmarshaller` over serde and quick-xml, `application/xml` codec |
| `spring-jms` | `ultrafast-jms` | partial | `MessagingTemplate` over AMQP 0.9.1 (RabbitMQ) and in-memory brokers, `@JmsListener` containers |
| `spring-messaging` | `ultrafast-messaging` | partial | `Message`, channels, converters, STOMP 1.2 codec, simple broker, `@MessageMapping`, `SimpMessagingTemplate` |
| `spring-web` | `ultrafast-web` | partial | HTTP model, `MediaType` negotiation, `PathPattern`, codecs, CORS, `UriComponentsBuilder`, `RestClient` |
| `spring-webmvc` | `ultrafast-webmvc` + `ultrafast-web-macros` | partial | `DispatcherServlet` pipeline on hyper, `@RestController`, argument resolvers, validation, `@ExceptionHandler`/`@ControllerAdvice`, interceptors, view resolvers |
| `spring-webflux` | `ultrafast-webflux` | partial | router functions, `ServerRequest`/`ServerResponse`, SSE and streaming, `WebFilter`, `WebClient`, annotated controllers |
| `spring-websocket` | `ultrafast-websocket` | partial | `WebSocketHandler`, handshake with origin check, STOMP over WebSocket (no SockJS) |
| `spring-test` | `ultrafast-test` | partial | in-process MockMvc, request matchers, test bean overrides and context caching, PostgreSQL SQL fixtures, loopback HTTP client |
| `spring-core-test` | `ultrafast-core-test` | partial | test fixtures and resource helpers |

The facade crate `ultrafast` re-exports every crate behind a cargo feature of the same short
name (`web`, `webmvc`, `tx`, `jdbc`, ...). The default feature is `context`.

## Compatibility ledger

Spring's own JUnit tests are the correctness oracle. For each module, tests from
`<module>/src/test/java` in the Spring Framework source (tag `v7.0.11`) are ported to Rust
and named after the original. For example,
`DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching` becomes
`default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`.

Every ported test is recorded in [`compat/mapping/<spring-module>.toml`](compat/mapping).
Some tests cannot apply to Rust (pure reflection, class loading, Java serialization). They
are recorded as `not-applicable` with a reason and counted separately, never as passed.
Behaviour gaps found while porting are listed per module in [`docs/compat/`](docs/compat/).

`cargo xtask compat` runs every ledgered test and writes
[`compat/compat.json`](compat/compat.json). The table below is generated from that file.
The [compatibility workflow](.github/workflows/compat.yml) checks that the ledger stays current.

| Spring module | crate | Upstream tests | ported and passing | ported, failing | not applicable | ported |
|---|---|---:|---:|---:|---:|---:|
| `spring-aop` | `ultrafast-aop` | 440 | 144 | 0 | 40 | 32.7% |
| `spring-aspects` | `ultrafast-aspects` | 106 | 12 | 0 | 15 | 11.3% |
| `spring-beans` | `ultrafast-beans` | 1,899 | 318 | 0 | 124 | 16.7% |
| `spring-boot` | `ultrafast-boot` | 3,577 | 10 | 0 | 0 | 0.3% |
| `spring-boot-actuator` | `ultrafast-actuator` | 587 | 6 | 0 | 0 | 1.0% |
| `spring-boot-autoconfigure` | `ultrafast-boot` | 676 | 31 | 0 | 0 | 4.6% |
| `spring-context` | `ultrafast-context` | 3,268 | 281 | 0 | 168 | 8.6% |
| `spring-context-indexer` | absorbed | 26 | 0 | 0 | 0 | 0.0% |
| `spring-context-support` | `ultrafast-context-support` | 173 | 57 | 0 | 0 | 32.9% |
| `spring-core` | `ultrafast-core` | 3,960 | 420 | 0 | 168 | 10.6% |
| `spring-core-test` | `ultrafast-core-test` | 189 | 9 | 0 | 3 | 4.8% |
| `spring-data-commons` | `ultrafast-data-jpa` | 2,565 | 46 | 0 | 0 | 1.8% |
| `spring-data-jpa` | `ultrafast-data-jpa` | 1,957 | 10 | 0 | 0 | 0.5% |
| `spring-expression` | `ultrafast-expression` | 1,020 | 494 | 0 | 169 | 48.4% |
| `spring-instrument` | absorbed | 0 | 0 | 0 | 0 | n/a |
| `spring-jdbc` | `ultrafast-jdbc` | 862 | 191 | 0 | 6 | 22.2% |
| `spring-jms` | `ultrafast-jms` | 502 | 61 | 0 | 1 | 12.2% |
| `spring-messaging` | `ultrafast-messaging` | 907 | 201 | 0 | 175 | 22.2% |
| `spring-orm` | `ultrafast-orm` | 229 | 40 | 0 | 182 | 17.5% |
| `spring-oxm` | `ultrafast-oxm` | 62 | 23 | 0 | 39 | 37.1% |
| `spring-r2dbc` | `ultrafast-r2dbc` | 209 | 68 | 0 | 0 | 32.5% |
| `spring-security-config` | `ultrafast-security` | 3,007 | 16 | 0 | 0 | 0.5% |
| `spring-security-core` | `ultrafast-security` | 1,392 | 15 | 0 | 0 | 1.1% |
| `spring-security-web` | `ultrafast-security` | 2,533 | 8 | 0 | 0 | 0.3% |
| `spring-test` | `ultrafast-test` | 3,607 | 87 | 0 | 1 | 2.4% |
| `spring-tx` | `ultrafast-tx` | 407 | 153 | 0 | 16 | 37.6% |
| `spring-web` | `ultrafast-web` | 3,002 | 454 | 0 | 8 | 15.1% |
| `spring-webflux` | `ultrafast-webflux` | 1,430 | 376 | 0 | 50 | 26.3% |
| `spring-webmvc` | `ultrafast-webmvc` | 2,086 | 280 | 0 | 0 | 13.4% |
| `spring-websocket` | `ultrafast-websocket` | 357 | 48 | 0 | 183 | 13.4% |
| `thymeleaf` | `ultrafast-thymeleaf` | 1,229 | 5 | 0 | 0 | 0.4% |
| **total** | | **42,264** | **3,864** | **0** | **1,348** | **9.1%** |

"Upstream tests" uses the [counting rules for each reference](compat/README.md#counting-rule-totals).
"Ported and passing" counts ledger entries whose Rust test passes under `cargo test`.
A failing, ignored or missing test makes `cargo xtask compat --check` fail.

## Roadmap

The [drop-in roadmap](docs/dropin.md#roadmap-and-coverage) tracks the plugin builds,
application parity, and coverage beyond the Rust runtime milestones below.

1. **Foundation**: workspace, CI, crate skeletons, license, compatibility ledger tool. *Done.*
2. **Core container**: DI (`core`, `beans`, `context`), `Environment` and property sources, SpEL. *Working; porting continues.*
3. **Web**: `spring-web` and Spring MVC on hyper, with a differential test against Java. *Working.*
4. **AOP, transactions and JDBC**: compile-time advice, `#[transactional]`, `JdbcTemplate` on sqlx. *Working.*
5. **PetClinic and benchmarks**: the PetClinic port (92 differential cases, no mismatches under the suite's comparison rules) and the benchmark harness. *Done. Throughput still needs a re-run on an idle host.*
6. **Reactive, WebSocket and messaging**: WebFlux, WebSocket/STOMP, `spring-messaging`. *Working.*
7. **Data**: R2DBC, OXM, and JMS have working slices. The PostgreSQL ORM powers the PetClinic repositories.
8. **context-support**: caches, mail and scheduling. *Working.* Wiring `@Cacheable("vets")` into PetClinic is still open.
9. **Test tooling**: `spring-test` and `spring-core-test` equivalents (MockMvc, test contexts, fixtures, and HTTP tests). *Working; coverage is partial.*
10. **Tools**: [`ultrafast migrate`](docs/migrate.md) and [`ultrafast new`](docs/getting-started.md) are available. Migration still requires manual review.

## For Java developers

**Start a project.** [Install the CLI and run `ultrafast new`](docs/getting-started.md).
The generated project has a `/hello` controller and its own Cargo workspace. To wire an
existing Rust project by hand, add the facade and enable the features you need. This example
follows [`apps/petclinic`](apps/petclinic/Cargo.toml):

```toml
[dependencies]
ultrafast = { package = "spring-ultrafast", path = "../spring-ultrafast/crates/ultrafast", features = ["webmvc", "web", "tx", "jdbc", "orm"] }
tokio = { version = "1", features = ["rt", "rt-multi-thread", "macros"] }
serde = { version = "1", features = ["derive"] }
```

Then put `#[application]` on one struct in your crate root (your `@SpringBootApplication`)
and call `ultrafast::context::run::<App>().await` from `main`, as
[`examples/hello-web`](examples/hello-web/src/main.rs) does.

**Annotation mapping.** The common annotations are below. The full table, with every
attribute that exists today, is in [`docs/annotation-mapping.md`](docs/annotation-mapping.md).

| Spring | spring-ultrafast |
|---|---|
| `@SpringBootApplication` + `SpringApplication.run` | `#[application] struct App;` + `ultrafast::context::run::<App>().await` |
| `@Component`, `@Service`, `@Repository`, `@Controller` | `#[component]`, `#[service]`, `#[repository]`, `#[controller]` |
| `@Configuration` + `@Bean` | `#[configuration]` (on the struct and its `impl`) + `#[bean]` |
| `@Autowired`, constructor injection | `Arc<T>` fields are injected by type; no annotation |
| `@Qualifier("x")`, `@Primary`, `@Lazy`, `@Scope("prototype")` | `#[qualifier("x")]`, `#[primary]`, `#[lazy]`, `#[scope("prototype")]` |
| `@Value("${key:default}")`, `@ConfigurationProperties(prefix = "app")` | `#[value("${key:default}")]`, `#[configuration_properties(prefix = "app")]` |
| `@Profile("dev")`, `@EventListener` | `#[profile("dev")]`, `#[event_listener]` |
| `@RestController`, `@GetMapping("/x")`, `@PathVariable`, `@Valid @RequestBody` | `#[rest_controller]`, `#[get_mapping("/x")]`, `#[path_variable]`, `#[valid] #[request_body]` |
| `@ExceptionHandler`, `@RestControllerAdvice` | `#[exception_handler]`, `#[rest_controller_advice]` |
| `@Transactional(propagation = REQUIRES_NEW)` | `#[transactional(propagation = "REQUIRES_NEW")]` on an `async fn` |
| `@Cacheable("books")` | `#[cacheable("books", key = "#isbn")]` |
| `@Scheduled(fixedRate = 1000)` | `#[scheduled(fixed_rate_ms = 1000)]` inside a `#[scheduling]` impl |
| `@MessageMapping` + `@SendTo`, `@JmsListener` | `#[message_mapping(..)]` + `#[send_to(..)]`, `#[jms_listener(destination = "q")]` |

**Configuration.** `application.yml` and `application.properties` in the crate's
`resources/` directory are embedded at compile time, and `./application.yml` and `./config/`
override them at run time. Profile files (`application-dev.yml`), environment variables with
relaxed binding (`SERVER_PORT` → `server.port`) and `--key=value` arguments follow Spring
Boot's precedence. Spring property names such as `server.port`, `spring.datasource.url` and
`spring.profiles.active` work the same way.

**Migration.** [`ultrafast migrate`](docs/migrate.md) translates supported Java declarations
and writes `MIGRATION_TODO.md` with source locations for unsupported behavior. The generated
PetClinic compiles but is not a runtime-equivalent replacement for the Java application.

## Documentation

- [`docs/getting-started.md`](docs/getting-started.md): install the CLI and create a starter
- [`docs/migrate.md`](docs/migrate.md): convert Java sources and review what still needs porting
- [`docs/architecture.md`](docs/architecture.md): the compile-time container, the request
  pipeline, and how the transaction context travels
- [`docs/annotation-mapping.md`](docs/annotation-mapping.md): every Spring annotation and its attribute
- [`docs/benchmarks.md`](docs/benchmarks.md): benchmark method, hardware and caveats
- [`docs/compat/`](docs/compat/): behaviour gaps found per module while porting Spring's tests
- Design notes next to the code: [`ultrafast-context`](crates/ultrafast-context/DESIGN.md),
  [`ultrafast-webmvc`](crates/ultrafast-webmvc/DESIGN.md),
  [`ultrafast-webflux`](crates/ultrafast-webflux/DESIGN.md)
- [`bench/README.md`](bench/README.md), [`compat/README.md`](compat/README.md),
  [`difftest/petclinic/README.md`](difftest/petclinic/README.md)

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
No. spring-ultrafast is not a JVM. The planned [drop-in build](docs/dropin.md) takes Java
sources and resources, and reads dependency signatures from the build classpath; it does
not run an existing jar. The separate [migration tool](docs/migrate.md) also works from
Java sources, but generates Rust for manual review rather than an equivalent binary.

**Is this affiliated with Spring, VMware or Broadcom?**
No. It is an independent community project. See [Trademarks](#trademarks).

**Why not just use GraalVM native image?**
GraalVM native image with Spring AOT is a good option. It removes most of the JVM's startup
and memory cost for existing Java code, and it keeps Java semantics and the Java ecosystem,
which is a big advantage. In the [benchmark](#benchmarks), the native image started in 187 ms
and used 150.3 MB idle. The same app on the JVM took 3,358 ms and 509.1 MB.

Its costs are long builds, reachability metadata for reflection and proxies, and a garbage
collector at run time. The native build took 341 s in that run, against 10 s for the jar
(both recorded in the [results JSON](bench/results/2026-12-08-apple-m4-pro-14c.json)).
The drop-in goal is to preserve application behavior through translation to Rust, not to
run arbitrary JVM bytecode. Java APIs without a faithful Rust implementation fail the
build. The benchmark above measures a hand-written port, not that translation path.

**What is the license?**
Apache License 2.0, the same as Spring Framework. See [License](#license).

## Contributing

Help close a drop-in coverage gap or port an upstream test. Read
[CONTRIBUTING.md](CONTRIBUTING.md) for the mapping and compatibility ledger workflows and
for commit conventions (Conventional Commits, signed off with `git commit -s`).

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
