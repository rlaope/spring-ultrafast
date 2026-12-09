---
title: Module Map
description: Each Spring module, the Rust crate that stands in for it, its state, and the tests that compare it with Spring.
---

# Module Map {#module-map}

Each Spring module maps to a Rust crate, or is absorbed into the compile-time macros because its job moves to the build. The facade crate `ultrafast` re-exports the crates behind cargo features with the same short names (`web`, `webmvc`, `tx`, `jdbc`, …).

States used on this page:

- **partial**: the crate works, has tests and examples, and has known gaps listed in `docs/compat/`. No module passes all of Spring's applicable tests yet.
- **absorbed**: the module's job happens at compile time, so there is no runtime crate.
- **experimental**: native runtime adapters exist, but unchanged Java configuration for this module is not yet translated.

The "ported" column is the share of upstream tests that are ported to Rust and pass. It comes from [`compat/compat.json`](https://github.com/rlaope/spring-ultrafast/blob/main/compat/compat.json); see [Compatibility](./compatibility.md#ledger) for the counting rules.

<div class="uf-modules">

## Spring Framework {#framework}

### Core container {#core-container}

| Spring module | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-core` | `ultrafast-core` | partial | <Fact k="module.spring-core.passing" /> / <Fact k="module.spring-core.total" /> | Type keys, `OrderComparator`, `ConversionService`, resources, `Environment`, property sources, placeholders, profiles |
| `spring-beans` | `ultrafast-beans` | partial | <Fact k="module.spring-beans.passing" /> / <Fact k="module.spring-beans.total" /> | `DefaultListableBeanFactory`: primary/fallback/priority resolution, scopes, aliases, lifecycle, post-processors, `ObjectProvider` |
| `spring-context` | `ultrafast-context` + `ultrafast-macros` | partial | <Fact k="module.spring-context.passing" /> / <Fact k="module.spring-context.total" /> | `ApplicationContext`, stereotypes, `@Configuration`/`@Bean`, `@Value`, `@Profile`, `@ConfigurationProperties`, events, `SmartLifecycle`, compile-time graph check |
| `spring-context-indexer` | absorbed into `ultrafast-macros` | absorbed | <Fact k="module.spring-context-indexer.passing" /> / <Fact k="module.spring-context-indexer.total" /> | Registration happens at build time, so there is no index to generate |
| `spring-context-support` | `ultrafast-context-support` | partial | <Fact k="module.spring-context-support.passing" /> / <Fact k="module.spring-context-support.total" /> | `@Cacheable`/`@CachePut`/`@CacheEvict` on moka, `@Scheduled` (fixed rate, fixed delay, cron), `@Async`, SMTP mail |
| `spring-expression` | `ultrafast-expression` | partial | <Fact k="module.spring-expression.passing" /> / <Fact k="module.spring-expression.total" /> | SpEL parser and evaluator: operators, selection and projection, templates, `T(..)` and `@bean` through registries |
| `spring-instrument` | absorbed into the attribute macros | absorbed | <Fact k="module.spring-instrument.passing" /> / <Fact k="module.spring-instrument.total" /> | No JVM agent or load-time weaving; the macros weave at compile time |

**Compared against Spring by**

- `spring-core`: ported upstream tests such as `DefaultConversionServiceTests`, `StandardEnvironmentTests`, `ProfilesTests` and `PropertySourcesPropertyResolverTests`
- `spring-beans`: ported `DefaultListableBeanFactoryTests`, `AutowiredAnnotationBeanPostProcessorTests` and `CustomEditorTests`
- `spring-context`: ported `ConfigurationClassPostProcessorTests`, `GenericApplicationContextTests` and `AnnotationConfigApplicationContextTests`; `trybuild` compile-fail tests in `crates/ultrafast-macros/tests/ui/` pin the error for a missing bean, an ambiguous bean and a cycle
- `spring-context-support`: ported `CronExpressionTests`, `TransactionAwareCacheDecoratorTests` and cache-manager tests
- `spring-expression`: ported `ParsingTests`, `SpelDocumentationTests` and `OperatorTests`

### AOP and transactions {#aop-tx}

| Spring module | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-aop` | `ultrafast-aop` | partial | <Fact k="module.spring-aop.passing" /> / <Fact k="module.spring-aop.total" /> | `#[aspect]` with before/after/around advice, AspectJ-style pointcuts, compile-time weaving (aspects of the same crate only) |
| `spring-aspects` | `ultrafast-aspects` | partial | <Fact k="module.spring-aspects.passing" /> / <Fact k="module.spring-aspects.total" /> | `AnnotationTransactionAspect` (`#[transactional]` weaving) |
| `spring-tx` | `ultrafast-tx` | partial | <Fact k="module.spring-tx.passing" /> / <Fact k="module.spring-tx.total" /> | `PlatformTransactionManager` engine, all 7 propagation modes, rollback rules, `TransactionTemplate`, synchronizations; transaction state in a tokio task-local |

**Compared against Spring by**

- `spring-aop`: ported `AspectJExpressionPointcutTests`, `MethodMatchersTests` and the proxy behavior cases of `CglibAopProxyKotlinTests` and `JdkDynamicAopProxyKotlinTests`
- `spring-aspects`: ported `TransactionAspectTests`
- `spring-tx`: ported `AbstractTransactionAspectTests`, `TransactionSupportTests` and their reactive counterparts

### Data access {#data-access}

| Spring module | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-jdbc` | `ultrafast-jdbc` | partial | <Fact k="module.spring-jdbc.passing" /> / <Fact k="module.spring-jdbc.total" /> | `JdbcTemplate`, `NamedParameterJdbcTemplate`, `SimpleJdbcInsert`, `DataSourceTransactionManager`, SQLSTATE translation; PostgreSQL, MySQL, MariaDB; H2 initialization scripts compiled for SQLite |
| `spring-r2dbc` | `ultrafast-r2dbc` | partial | <Fact k="module.spring-r2dbc.passing" /> / <Fact k="module.spring-r2dbc.total" /> | `DatabaseClient`, bind markers, named parameters, `R2dbcTransactionManager` |
| `spring-orm` | `ultrafast-orm` | partial | <Fact k="module.spring-orm.passing" /> / <Fact k="module.spring-orm.total" /> | Entity and repository macros, CRUD, derived and named queries, paging, explicit relationship loading; no JPA provider, no lazy proxies |
| `spring-oxm` | `ultrafast-oxm` | partial | <Fact k="module.spring-oxm.passing" /> / <Fact k="module.spring-oxm.total" /> | `Marshaller`/`Unmarshaller` over serde and quick-xml, `application/xml` codec |

**Compared against Spring by**

- `spring-jdbc`: ported `JdbcTemplateTests`, `JdbcTemplateQueryTests` and `DataSourceTransactionManagerTests`; the `Database CI` workflow runs the suites against PostgreSQL 17, MySQL 8.4 and MariaDB 11.4, and compares PetClinic rows with real H2
- `spring-r2dbc`: ported `NamedParameterUtilsTests`, `DefaultDatabaseClientTests` and bind-marker tests; database integration tests
- `spring-orm`: ported `JpaTransactionManagerTests` and `AbstractContainerEntityManagerFactoryIntegrationTests` cases against PostgreSQL; the PetClinic repositories
- `spring-oxm`: ported `XStreamMarshallerTests` and `Jaxb2MarshallerTests` cases

### Web {#web}

| Spring module | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-web` | `ultrafast-web` | partial | <Fact k="module.spring-web.passing" /> / <Fact k="module.spring-web.total" /> | HTTP model, `MediaType` negotiation, `PathPattern`, codecs, CORS, `UriComponentsBuilder`, `RestClient` |
| `spring-webmvc` | `ultrafast-webmvc` + `ultrafast-web-macros` | partial | <Fact k="module.spring-webmvc.passing" /> / <Fact k="module.spring-webmvc.total" /> | `DispatcherServlet` pipeline on hyper, `@RestController`, argument resolvers, validation, `@ExceptionHandler`/`@ControllerAdvice`, interceptors, view resolvers |
| `spring-webflux` | `ultrafast-webflux` | partial | <Fact k="module.spring-webflux.passing" /> / <Fact k="module.spring-webflux.total" /> | Router functions, `ServerRequest`/`ServerResponse`, SSE and streaming, `WebFilter`, `WebClient`, annotated controllers |
| `spring-websocket` | `ultrafast-websocket` | partial | <Fact k="module.spring-websocket.passing" /> / <Fact k="module.spring-websocket.total" /> | `WebSocketHandler`, handshake with origin check, STOMP over WebSocket (no SockJS) |

**Compared against Spring by**

- `spring-web`: ported `UriComponentsBuilderTests`, `PathPatternTests`, `MediaTypeTests` and `ResponseEntityTests`; `fuzz/web` exercises path matching and request parsing
- `spring-webmvc`: ported `ServletAnnotationControllerHandlerMethodTests`, `RequestMappingInfoHandlerMappingTests` and request-condition tests; `difftest/run-hello.sh` (<Fact k="difftest.hello" /> cases against Spring Boot 4); the PetClinic difftest (<Fact k="difftest.petclinic" /> cases)
- `spring-webflux`: ported `WebClientIntegrationTests`, `DefaultServerResponseBuilderTests` and `RequestPredicatesTests`; backpressure tests
- `spring-websocket`: ported `StompSubProtocolHandlerTests` and `OriginHandshakeInterceptorTests`; the SockJS tests are marked not applicable

### Messaging {#messaging}

| Spring module | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-messaging` | `ultrafast-messaging` | partial | <Fact k="module.spring-messaging.passing" /> / <Fact k="module.spring-messaging.total" /> | `Message`, channels, converters, STOMP 1.2 codec, simple broker, `@MessageMapping`, `SimpMessagingTemplate` |
| `spring-jms` | `ultrafast-jms` | partial | <Fact k="module.spring-jms.passing" /> / <Fact k="module.spring-jms.total" /> | `MessagingTemplate` over AMQP 0.9.1 (RabbitMQ) and in-memory brokers, `@JmsListener` containers |

**Compared against Spring by**

- `spring-messaging`: ported `MessageHeaderAccessorTests`, `StompDecoderTests`, `MessageBuilderTests` and `DefaultSubscriptionRegistryTests`
- `spring-jms`: ported `SimpleJmsHeaderMapperTests` and `JmsMessagingTemplateTests`; the `JMS (RabbitMQ)` workflow runs the crate against a real broker

### Test support {#test-support}

| Spring module | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-test` | `ultrafast-test` | partial | <Fact k="module.spring-test.passing" /> / <Fact k="module.spring-test.total" /> | In-process MockMvc, request matchers, test bean overrides and context caching, SQL fixtures, loopback HTTP client |
| `spring-core-test` | `ultrafast-core-test` | partial | <Fact k="module.spring-core-test.passing" /> / <Fact k="module.spring-core-test.total" /> | Test fixtures and resource helpers |

**Compared against Spring by**

- `spring-test`: ported `JsonPathResultMatchersTests`, `MockHttpServletRequestBuilderTests` and `ContentResultMatchersTests`
- `spring-core-test`: ported `ResourceFilesTests`

## Beyond the Framework {#beyond-framework}

These crates serve the drop-in build of real Spring Boot applications. Their ledger rows count every upstream test, and few are ported so far; the comparisons below are their main evidence today.

| Spring project | Rust crate | State | Ported | What works |
|---|---|---|---:|---|
| `spring-boot`, `spring-boot-autoconfigure` | `ultrafast-boot` | partial | <Fact k="module.spring-boot.passing" /> / <Fact k="module.spring-boot.total" />, <Fact k="module.spring-boot-autoconfigure.passing" /> / <Fact k="module.spring-boot-autoconfigure.total" /> | Build-time auto-configuration planning with startup re-evaluation, config data and binding, DataSource, SQL initialization, servlet server properties, Jackson options, caches, messages, validation |
| `spring-boot-actuator` | `ultrafast-actuator` | partial | <Fact k="module.spring-boot-actuator.passing" /> / <Fact k="module.spring-boot-actuator.total" /> | `health`, `info`, mappings, exposure rules, a separate management port, Prometheus scrape of HTTP and process metrics |
| `spring-data-commons`, `spring-data-jpa` | `ultrafast-data-jpa` | partial | <Fact k="module.spring-data-jpa.passing" /> / <Fact k="module.spring-data-jpa.total" /> | Derived-query parsing (`PartTree`), a JPQL planner that emits dialect SQL, source-located errors for unsupported grammar |
| `spring-security-*` | `ultrafast-security` | experimental | <Fact k="module.spring-security-web.passing" /> / <Fact k="module.spring-security-web.total" /> (web) | `HttpSecurity` and `FilterChainProxy`, form and Basic login, CSRF, CORS, HS256/RS256 JWT, `@PreAuthorize` with a SpEL subset |
| `thymeleaf` | `ultrafast-thymeleaf` | partial | <Fact k="module.thymeleaf.passing" /> / <Fact k="module.thymeleaf.total" /> | Standard and Spring dialect subset used by PetClinic, caches, build-time preflight of templates |

**Compared against Spring by**

- `spring-boot`, `spring-boot-autoconfigure`: `boot_*` tests; `tests/petclinic_postgres.rs` starts the hand-ported PetClinic context without its hand-written database beans
- `spring-boot-actuator`: Ledger entries for `InfoEndpointTests` and `MappingsEndpointTests` cases (`tests/endpoints.rs`; added after the committed `compat.json` snapshot); `petclinic_diff.py` compares health, info and mappings with the running Java PetClinic
- `spring-data-commons`, `spring-data-jpa`: `tests/jpql.rs` compares query results with Hibernate 7.4 on the same fixture (`tests/hibernate/`); `tests/part_tree.rs` ports `PartTreeUnitTests` cases
- `spring-security-*`: A Java twin on real Spring Boot 4.2 and Spring Security is compared with the Rust sample: login, sessions, denial, CSRF and JWT
- `thymeleaf`: The twelve unmodified PetClinic templates render byte for byte like Thymeleaf 3.1.7 on Spring 7.0.11 (`tests/petclinic.rs`)

## Build tooling {#tooling}

These crates have no Spring counterpart. They turn Java into Rust.

| Crate | Role | Checked by |
|---|---|---|
| `ultrafast-javac` | Attributes Java 17–25 sources with OpenJDK's compiler; reads classpath signatures | Tests against `javac`, `javap` and `jar` from the same JDK; pinned PetClinic and RealWorld attribution with 0 unresolved references |
| `ultrafast-translate` | Lowers HIR to Rust with Java semantics; mapping registry | `tests/golden.rs` compiles Java probes, runs them on a JVM and compares stdout with the generated Rust; `tests/adapter.rs` does the same for a mapped adapter |
| `ultrafast-cli` | `ultrafast build`, `new`, `migrate` | CLI tests, including a migration of the pinned PetClinic that must pass `cargo check` |
| `ultrafast` | Facade crate with one cargo feature per module | Workspace build and tests |

</div>

<p class="uf-source">Sources: <code>README.md</code> (module map), <code>crates/*/Cargo.toml</code>, <code>crates/*/README.md</code>, <code>crates/*/DESIGN.md</code>, <code>crates/*/tests/</code>, <code>compat/compat.json</code>, <code>.github/workflows/</code>.</p>
