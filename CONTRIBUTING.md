# Contributing to spring-ultrafast

Thank you for helping. spring-ultrafast re-implements the Spring Framework in Rust, and its
correctness is measured by Spring's own JUnit tests. The most useful contribution is a
ported Spring test that passes.

## Setup

- Rust stable (the version in `rust-toolchain.toml` is picked up automatically; the minimum
  supported version is 1.88, edition 2024).
- PostgreSQL 17 for database tests. Tests read `DATABASE_URL` and default to
  `postgres://ultrafast:ultrafast@localhost:5432/ultrafast`. A test suite that needs a
  database creates its own database or schema (for example `CREATE DATABASE uf_tx_test`) so
  suites can run in parallel.
- The Spring Framework source at the version we track (`v7.0.11`), cloned anywhere, as the
  reference for porting.

Before opening a pull request, run what CI runs:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Porting a Spring test

1. **Pick a real test.** Take it from the reference module's `src/test/java`. Prefer tests
   that define behaviour (resolution rules, error cases, ordering, edge cases). Do not port
   trivial getter tests to pad the numbers. Do not invent behaviour that Spring does not
   test or document.
2. **Name it after the original.** Convert `ClassName#methodName` to snake case and join
   with a double underscore. Spring
   `DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching`
   becomes the Rust test function
   `default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`,
   in a test file under the crate's `tests/` directory.
3. **Record it in the ledger.** Add an entry to `compat/mapping/<spring-module>.toml`:

   ```toml
   [[test]]
   spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
   rust = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
   status = "ported"
   ```

   A test counts as ported only when it is in the ledger **and** passes under `cargo test`.
4. **Mark what cannot apply.** Tests that only make sense on the JVM (pure reflection,
   class loading, Java object serialization) go in the ledger with
   `status = "not-applicable"` and a one-line `reason`. They are counted separately and
   never as passed.
5. **No fake green.** Never `#[ignore]` or skip a test to make a run look green, and never
   leave `todo!()` or `unimplemented!()` in a code path that a passing test claims to cover.
6. **Run the ledger.** `cargo xtask compat` runs every ledgered test and updates
   `compat/compat.json`; `cargo xtask compat --check` fails if the ledger and the results
   disagree.

## Design rules

- Spring-shaped API, Rust-native internals. Attribute names mirror Spring annotations in
  `snake_case` (`#[service]`, `#[transactional]`, `#[get_mapping("/x")]`).
- No runtime reflection and no runtime proxies: work that Spring does at startup happens at
  compile time in procedural macros or generated code.
- Every public item has a doc comment naming the Spring type it corresponds to, for example
  `/// Spring: org.springframework.transaction.annotation.Transactional`.
- Each crate declares its own dependency versions in its own `Cargo.toml`. New crates are
  added by creating a directory under `crates/`, `examples/` or `apps/`; the root
  `Cargo.toml` uses globs and does not need to change.

## Commits

- Use [Conventional Commits](https://www.conventionalcommits.org/):
  `<type>(<scope>): <summary>`, for example
  `feat(tx): transactional macro with 7 propagation modes` or
  `test(beans): port DefaultListableBeanFactoryTests autowiring cases`.
- Sign off every commit (`git commit -s`) to certify the
  [Developer Certificate of Origin](https://developercertificate.org/).
- Keep commits focused: one working step per commit, with tests passing.
- Write code, comments, docs and commit messages in English.

## License

By contributing you agree that your contributions are licensed under the Apache License,
Version 2.0, as described in [LICENSE](LICENSE) and [NOTICE](NOTICE).
