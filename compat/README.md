# Compatibility ledger

Upstream JUnit tests are the correctness oracle for spring-ultrafast.
This directory tracks how many of them have been ported to Rust and pass.

## Commands

```sh
cargo xtask compat                 # run ledger tests, write compat/compat.json, print a markdown table
cargo xtask compat --check         # drift gate: exit 1 if compat.json is stale or a mapped test is missing/failing/ignored
cargo xtask compat totals --spring-src <spring-framework checkout>   # refresh Framework totals only
```

To regenerate `compat/totals.json` from all reference checkouts, set `refs` to their parent
and run:

```sh
cargo xtask compat totals \
  --project "spring-framework=$refs/spring-framework" \
  --project "spring-boot=$refs/spring-boot" \
  --project "spring-security=$refs/spring-security" \
  --project "spring-data-jpa=$refs/spring-data-jpa" \
  --project "spring-data-commons=$refs/spring-data-commons" \
  --project "thymeleaf=$refs/thymeleaf"
```

Use any subset to refresh just those projects. `--spring-src` is an alias for
`--project spring-framework=<path>`. After refreshing totals, run `cargo xtask compat` to
regenerate `compat/compat.json`. `--root <dir>` points the tool at another ledger root
(used by the tests).

The [Compatibility ledger workflow](../.github/workflows/compat.yml) runs `cargo xtask compat --check`
on pull requests and pushes to `main`, with PostgreSQL 17 and RabbitMQ 3. To reproduce it locally,
provide `DATABASE_URL` and `AMQP_ADDR` for equivalent disposable services. Regenerate and commit
`compat/compat.json` whenever a ledger or the upstream totals change. The separate Database CI
workflow exercises the feature-gated MySQL and MariaDB integration suites.

## Files

- `totals.json` — `{ "spring-tx": 407, ... }`, generated from the reference checkouts so CI does not need them.
  22 Spring Framework modules plus nine modules from the new upstreams; `spring-instrument` remains 0.
- `mapping/<spring-module>.toml` — one ledger per module (owned by the node that ports that module).
  Missing or empty ledgers mean no tests are mapped yet. An empty file without a matching total is ignored;
  a populated ledger without a matching total is an error.
- `compat.json` — `{ module: { total, ported_passing, ported_failing, not_applicable } }`, computed.

## Counting rule (totals)

Count lines in `.java` and `.kt` files under each listed module's `src/test` whose first token
is `@Test`, `@ParameterizedTest` or `@TestFactory` (word boundary, so `@TestInstance` does not
match). One annotation = one test, regardless of parameter sets or dynamic tests produced.
Spring Framework keeps its original rule, which also counts `@RepeatedTest`.
Reference check: `spring-tx` 407, `spring-expression` 1020, `spring-beans` 1899.

| Project | Reference | Source modules |
|---|---|---|
| `spring-framework` | `v7.0.11` | The existing `spring-*` modules at the checkout root |
| `spring-boot` | `3a36e91f` | `core/spring-boot`, `core/spring-boot-autoconfigure`, `module/spring-boot-actuator` |
| `spring-security` | `00d5006` | `core`, `web`, `config` (ledger names have the `spring-security-` prefix) |
| `spring-data-jpa` | `e95dca8` | `spring-data-jpa` (not `spring-data-envers`) |
| `spring-data-commons` | `4.2.0` (`8b2c7ff1`) | Checkout root, matching the JPA checkout's `springdata.commons` version |
| `thymeleaf` | `d9b7d84` | JUnit suites under `tests/thymeleaf-tests-{core,spring5,spring6,springsecurity5,springsecurity6}`, combined into `thymeleaf` |

## Ledger format

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust   = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"

[[test]]
spring = "org.springframework.core.SomeReflectionTests#readsPrivateField"
status = "not-applicable"
reason = "pure Java reflection"
```

- `spring` must be `pkg.Class#method` and unique within a file.
- `rust` is `<crate>::<test-binary>::<libtest name>`. The binary is the file name under
  `tests/` (`tests/foo.rs` -> `foo`), `lib` for unit tests in `src/lib.rs`, `main` for `src/main.rs`.
  The libtest name is exactly what `cargo test` prints (`module::fn` for nested modules).
  Crate names may use `_` or `-`.
- `status = "ported"` counts as passing only if `cargo test -p <crate>` prints `test <name> ... ok` in that binary.
  Failed, ignored or missing tests count as failing and make the tool exit 1.
- `status = "not-applicable"` needs a one-line `reason`; counted separately, never as passed.
