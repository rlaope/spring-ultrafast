---
title: The ultrafast CLI
description: ultrafast new, ultrafast migrate and ultrafast build --check-only.
---

# The ultrafast CLI {#cli}

The `ultrafast` command has three subcommands:

| Command | Does | Use it to |
|---|---|---|
| `ultrafast new` | Generates a standalone Rust starter project | Start a Rust application on the runtime |
| `ultrafast migrate` | Converts Java sources into a Rust starting point and a review list | Port a Java application to Rust by hand, with help |
| `ultrafast build` | Attributes a Java project, checks lowering and generates Rust | Find out what blocks a drop-in build of your application |

Install it from the repository (Rust 1.88 or later):

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
```

## ultrafast new {#new}

```sh
ultrafast new hello-app
ultrafast new inventory-app --deps web,jdbc,tx
ultrafast new --help
```

- The name is 1–64 characters: a lowercase ASCII letter, then lowercase letters, digits, `-` or `_`. Rust keywords and reserved names are rejected.
- The command never writes into an existing path, even an empty directory.
- The starter always enables the `context` and `webmvc` features. `--deps` adds more; `--help` lists the names. Selecting `jdbc` or `tx` makes those APIs available; it does not start or configure a database.
- The project depends on the facade at a pinned Git revision. To build against a local checkout, pass the facade crate directory, not the workspace root:

```sh
ultrafast new local-app --deps web,jdbc,tx \
  --ultrafast-path /path/to/spring-ultrafast/crates/ultrafast
```

## ultrafast migrate {#migrate}

```sh
ultrafast migrate /path/to/java-project --out /path/to/migrated-app
cargo check --manifest-path /path/to/migrated-app/Cargo.toml
```

The input can be a Maven or Gradle root, `src/main`, `src/main/java`, or a plain Java source directory. The output is a standalone Rust 2024 library package. `migrate` converts what it recognizes: records and fields, JPA entities, MVC controllers with literal routes, stereotypes with constructor injection, `@Transactional`, Spring Data repository interfaces, common Lombok annotations, and `application*.properties`/`.yml` files (copied byte for byte).

Everything else becomes an item in `MIGRATION_TODO.md` with the Java file, line and original snippet. Unported methods return `MigrationError::Unported` and, once the generated controller advice is registered, answer HTTP 501. `migrate` produces a starting point for a manual port; it does not claim behavioral parity. The [full conversion table](https://github.com/rlaope/spring-ultrafast/blob/main/docs/migrate.md#what-is-converted) lists the limits of each row.

::: tip migrate and the build plugin are different paths
`migrate` produces Rust source that you then own and edit. The build plugin leaves the Java sources as the only source of truth and regenerates Rust on every build.
:::

## ultrafast build --check-only {#check-only}

`ultrafast build` is the command the Maven and Gradle plugins will call. `--check-only` stops before generating output or running Cargo: it resolves the project's real compile classpath, attributes every source with javac, validates the lowering, and reports every blocker it finds.

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
./target/debug/ultrafast build --java /path/to/app --check-only --report report.json
./target/debug/ultrafast build --java /path/to/app --java-release 25 --check-only
```

| Option | Meaning |
|---|---|
| `--java <ROOT>` | Project root containing `src/main/java` |
| `--check-only` | Attribute and validate lowering; write no output and do not compile Rust |
| `--report <FILE>` | Write a machine-readable list of unsupported features (with `--check-only`) |
| `--java-release <N>` | Java source release, 17 to 25 (default 17) |
| `--classpath <FILE>` | Classpath file from the invoking build plugin; otherwise the project's Maven or Gradle wrapper is run |
| `--mappings <DIR>` | Trusted mapping directory (repeatable) |
| `--adapter-crate <NAME=DIR>` | Trusted adapter crate source (repeatable) |
| `--main-class <CLASS>` | Main class, when the project has several |

Without `--check-only`, `--out <DIR>` chooses the generated workspace (default `target/ultrafast/gen`).

::: warning The wrappers are executed
To resolve the classpath, `ultrafast build` runs the project's own Maven or Gradle wrapper. Run it only on projects you trust.
:::

The repository keeps check-only reports for two pinned, unchanged upstream applications. Both commands exit nonzero because external symbols without mappings remain:

<CheckOnlyTable />

Each unmapped key in the report carries its source location and a prefilled issue link. These counts are the work list for the mapping registry. A check-only pass alone is not a build: the generated workspace still has to compile against real adapters, and the binary still has to match the JVM in differential tests.

<p class="uf-source">Sources: <code>docs/getting-started.md</code>, <code>docs/migrate.md</code>, <code>crates/ultrafast-cli/src/build/mod.rs</code>, <code>crates/ultrafast-cli/src/new/mod.rs</code>, <code>crates/ultrafast-translate/tests/reports/</code>.</p>
