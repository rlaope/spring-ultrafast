# Spring Boot runtime and build contract

The drop-in goal is unchanged Spring Boot applications. The translator resolves
`@SpringBootApplication`, component-scan roots, imports, exclusions, and component
stereotypes against the attributed Java program. It emits an explicit registry of
components and auto-configurations; the native runtime does not scan Rust types
or infer components from the filesystem. `SpringApplication.run` consumes this
registry, builds the environment, publishes the banner, and refreshes the
application context. The Boot runtime is also usable directly by Rust tests.

## Auto-configuration

Match against a snapshot of the resolved build classpath and the declared bean
names and types (including types provided through interfaces). Explicit user
beans enter the registry before auto-configuration. Sort candidates by their
`before`/`after` edges, using a stable ordering for ties. Ordering governs when
bean definitions are added, not their creation or dependency order. Conditions
on beans see definitions processed up to that point. Retain a startup plan for
property-dependent candidates and for downstream bean conditions, and evaluate
it against the final runtime environment before context refresh. Use resource
existence from the corresponding build or runtime resource root, not a JVM
reflection probe. Sibling auto-configurations (JPA, Thymeleaf, Security and
Actuator) register through the same contract rather than becoming mandatory
runtime dependencies.

## Configuration data and binding

The source order (lowest to highest) follows the pinned Boot external config
reference: defaults, annotation property sources, config data, `random.*`, OS
environment, system properties, JNDI, servlet context and servlet config init
parameters, `SPRING_APPLICATION_JSON`, command line, test properties, dynamic
test properties, test property sources, then devtools settings. Annotation
sources are only available during refresh; native callers supply sources whose
values are normally provided by JVM services. None are fabricated by the runtime.

Packaged base and profile-specific data are below external base and profile data.
Within a location a `.properties` file beats YAML, and later active profiles
win. Imports are above their declaring document, processed once, relative to that
resource unless their location is fixed. Missing required resources error;
`optional:` does not suppress malformed resources. Profile expansion includes
profile groups, preserves order, and honors document activation. Decide early
configuration from early sources and keep origin data for errors.

The binding API reads canonical property names, converts typed values, and
validates the bound result before diagrammed beans are refreshed. It does not
apply relaxed normalization to opaque map keys. `@EnableConfigurationProperties`
registers typed bindings; `logging.level.*` configures logger thresholds before
refresh. Values and errors are owned by the environment; bean factories receive
borrowed configuration and hand the context shared handles only where the
underlying framework requires them.

## Built-in modules and failure policy

DataSource adapts Hikari settings to the supported SQLx pool; JdbcTemplate and
the transaction manager share that pool. SQL initialization runs schema scripts
before data scripts, according to its mode, and errors are not reported as a
successful startup. Server properties govern port, context path, compression,
and the default `/error` representation. Jackson serialization options govern
JSON behavior. Validation, cache and JCache/Caffeine adapters, messages and
static/webjar resources each back off for explicit user configuration. Webjar
paths come from resolved build resources. The facade's starters opt into the
runtime features of crates that exist.

Any construct the translator or Boot planner cannot honor is a build diagnostic
with its Java or resource origin: `UF<code> unsupported <what> at <file>:<line>`
and a prefilled upstream issue URL. Runtime-dependent inputs that cannot be
honored fail startup; they must not create a differently behaving service.
Passing the hand-ported PetClinic suite is a regression check, not evidence of
the Java plugin swap.

## Runtime coverage in this crate

- Generated launchers compose `Plan` with `jdbc::register`, `web::register`,
  `messages::register`, `cache::register`, and `validation::register` when selected.
  Pass a factory seeded with user definitions to `Plan::evaluate_build` and use the
  same descriptor and resource inputs when calling `SpringApplication::run` or
  `run_servlet`. These calls are not translator wiring.
- The native servlet adapter serves HTTP/1.1, supports context paths and gzip,
  and adapts the MVC dispatcher fallback to Boot error attributes. It rejects
  nondefault exception/error details, TLS and HTTP/2 rather than claiming those
  options work. Static and webjar roots are supplied by the launcher; this crate
  does not extract classpath JARs itself. Error dispatch and content negotiation
  still need direct Java parity tests beyond the covered defaults.
- JDBC auto-configuration is PostgreSQL-only; the database node owns other
  drivers. SQL initialization supports UTF-8, the default separator, and
  fail-fast schema/data scripts. This does not implement every Hikari option.
- Native message bundles support UTF-8, locale/parent/default lookup and
  positional string arguments; Java `MessageFormat` date/number/choice types
  are not provided here. Jackson supports indentation and non-null inclusion;
  other configured options error. Cache uses native moka and does not implement
  every JCache/Jakarta API or Caffeine eviction rule.
- Boot source order is available for injected sources. JVM-only sources are
  not discovered natively. Additional work remains on config-data wildcards,
  profile/binder parity, and extracting origin locations for the translator's
  build diagnostics. A successful native smoke test is not drop-in parity.
