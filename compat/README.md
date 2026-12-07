# Compatibility ledger

Spring Framework's own JUnit tests are the correctness oracle for spring-ultrafast.
This directory tracks how many of them have been ported to Rust and pass.

## Commands

```sh
cargo xtask compat                 # run ledger tests, write compat/compat.json, print a markdown table
cargo xtask compat --check         # drift gate: exit 1 if compat.json is stale or any entry is missing/failing/ignored
cargo xtask compat totals --spring-src <spring-framework checkout>   # regenerate compat/totals.json
```

`--root <dir>` points the tool at another repository root (used by the tests).

## Files

- `totals.json` — `{ "spring-tx": 407, ... }`, generated from the reference source (tag `v7.0.11`) so CI does not need it.
  22 modules; `spring-instrument` has no tests and is listed with 0.
- `mapping/<spring-module>.toml` — one ledger per Spring module (owned by the node that ports that module).
- `compat.json` — `{ module: { total, ported_passing, ported_failing, not_applicable } }`, computed.

## Counting rule (totals)

Under `<module>/src/test` (all `.java` and `.kt` files), count lines whose first token is
`@Test`, `@ParameterizedTest`, `@TestFactory` or `@RepeatedTest` (word boundary, so
`@TestInstance` does not match). One annotation = one test, regardless of how many
parameter sets a parameterized test expands to. Reference check: `spring-tx` 407,
`spring-expression` 1020, `spring-beans` 1899 (1898 if `@TestFactory`/`@RepeatedTest` are excluded).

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
