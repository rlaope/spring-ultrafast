---
title: Contributing
description: Add a mapping for an unsupported Java API, report a gap, or port a Spring test into the compatibility ledger.
---

# Contributing {#contributing}

Useful contributions close a coverage gap and show that the result matches Java, or port an upstream Spring test to check the Rust runtime. The project is written and discussed in English. The full guide is [`CONTRIBUTING.md`](https://github.com/rlaope/spring-ultrafast/blob/main/CONTRIBUTING.md).

## Setup {#setup}

- Rust stable; `rust-toolchain.toml` selects the version. The minimum is 1.88, edition 2024.
- PostgreSQL 17 for database tests. Tests read `DATABASE_URL`.
- For porting tests, the upstream source at the tracked version (Spring Framework `v7.0.11`).

Before opening a pull request, run what CI runs:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Report an unsupported API {#report}

When a build stops with a `UF` diagnostic, the printed link opens the [unsupported Java API issue form](https://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml) prefilled with what the build knows. The form asks for:

| Field | Example |
|---|---|
| Fully qualified Java symbol | `java.util.List#add(Object)`, or the language construct |
| Library and version | Dependency coordinates and exact version, or the Java version |
| Sample code | The smallest Java example that triggers the diagnostic |
| UF diagnostic code | `UF0001` |

Review the prefilled text and remove secrets and private source before submitting.

## Add a mapping {#mapping}

An unknown external symbol stops the build with `UF0001`. To add support:

1. **Pin the behavior.** Record the fully qualified symbol and overload, the library version and a minimal reproducer. Run the same case on the JVM, or find the upstream test that defines the behavior.
2. **Write the adapter.** Put a Rust function in a trusted runtime crate. It uses the translator's heap for strings, arrays, exceptions and boxing, and returns Java exceptions as `Err(heap.throw("java.lang.…"))`, never as a Rust panic.
3. **Register it.** Add a TOML entry under `mappings/jdk/`, `mappings/spring/` or `mappings/libs/<library>/` with the symbol, the JVM descriptor, the Rust path, the crate and an optional feature:

```toml
version = 1

[[mapping]]
kind = "method"
symbol = "java.lang.Math#abs(int)"
descriptor = "(I)I"
static = true
rust = "adapter_fixture::abs"
crate = "adapter-fixture"
feature = "math"
```

4. **Prove it.** Add a translation regression test that compares the translated result with the JVM, error paths included. For application behavior, add an HTTP differential case. For Spring behavior, port the relevant upstream test into the ledger (below).

Never add a placeholder mapping or drop a behavior-changing call to make a build pass. If fidelity is not possible yet, leave the build error in place. The adapter contract (function signatures per `kind`, SAM interfaces, annotations, virtual slots) is specified in [`docs/design/mapping-registry.md`](https://github.com/rlaope/spring-ultrafast/blob/main/docs/design/mapping-registry.md).

## Port a Spring test into the ledger {#port-test}

1. **Pick a real test** from the reference module's `src/test/java`. Prefer tests that define behavior: resolution rules, error cases, ordering, edge cases.
2. **Name it after the original.** `ClassName#methodName` becomes snake case joined with a double underscore, in a file under the crate's `tests/` directory: `DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching` → `default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching`.
3. **Record it** in `compat/mapping/<spring-module>.toml`:

```toml
[[test]]
spring = "org.springframework.beans.factory.DefaultListableBeanFactoryTests#prototypeFactoryBeanIgnoredByNonEagerTypeMatching"
rust = "ultrafast-beans::default_listable_bean_factory_tests::default_listable_bean_factory_tests__prototype_factory_bean_ignored_by_non_eager_type_matching"
status = "ported"
```

4. **Mark what cannot apply.** JVM-only tests get `status = "not-applicable"` and a one-line `reason`.
5. **No fake green.** Never ignore or skip a test to make a run pass, and never use `assert!(true)`, `todo!()` or `unimplemented!()` on a covered path. If a port asserts less than upstream, record the omitted assertion in `docs/compat/gaps-<module>.md`.
6. **Run the ledger.** `cargo xtask compat` runs every ledgered test and updates `compat/compat.json`; `cargo xtask compat --check` fails when the ledger and the results disagree.

## Commits {#commits}

- [Conventional Commits](https://www.conventionalcommits.org/): `<type>(<scope>): <summary>`, for example `test(beans): port DefaultListableBeanFactoryTests autowiring cases`.
- Sign off every commit (`git commit -s`) for the [Developer Certificate of Origin](https://developercertificate.org/).
- Contributions are licensed under the Apache License, Version 2.0.

## This site {#this-site}

The documentation lives in [`site/`](https://github.com/rlaope/spring-ultrafast/tree/main/site) and is built with [VitePress](https://vitepress.dev/). The Spring reference documentation uses Antora, which was considered first; Antora has no built-in language switching, so four languages would need either one site per language or the version field reused as a language. VitePress locales give one navigation tree, one search index per language and a language switch that keeps the current page. English pages are in `site/src/`; Simplified Chinese, Korean and Japanese pages mirror them in `site/src/zh/`, `site/src/ko/` and `site/src/ja/`. Numbers are not typed into pages: they are read from the repository's data files by `site/.vitepress/data/facts.data.ts`, so every language shows the same values. A change to an English page should be mirrored in the three translations in the same pull request.

```sh
cd site
npm ci
npm run dev          # local preview
npm run build        # production build
npm run check-links  # fails on broken internal links
```

<p class="uf-source">Sources: <code>CONTRIBUTING.md</code>, <code>docs/dropin.md</code>, <code>docs/design/mapping-registry.md</code>, <code>.github/ISSUE_TEMPLATE/unsupported-api.yml</code>, <code>compat/README.md</code>.</p>
