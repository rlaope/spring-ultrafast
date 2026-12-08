# Migrate Java Spring sources to Rust

```sh
cargo install --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli --locked
ultrafast migrate /path/to/java-project --out /path/to/migrated-app
cargo check --manifest-path /path/to/migrated-app/Cargo.toml
```

The input can be a Maven/Gradle root, `src/main`, `src/main/java`, or a plain Java source directory. Use a new or empty destination outside the scanned tree. The output is a standalone Rust 2024 library package (MSRV 1.88) with its own workspace root and a pinned Git dependency on the Ultrafast facade. It does not need to be in the Ultrafast repository. To build against a particular local checkout instead, supply that checkout's facade crate directory:

```sh
cargo run -p ultrafast-cli -- migrate /path/to/java-project \
  --out /path/to/migrated-app --ultrafast-path "$PWD/crates/ultrafast"
```

The override is written as an absolute path. Omit it for a portable output manifest. The CLI doesn't build or run the original Java project, run SQL, or start a server.

## What is converted

| Java | Generated Rust |
| --- | --- |
| Records and common Java fields | Named Rust structs, record accessors and constructors; primitive, string, date, array, and some collection types. JDK nullability and collection contracts may differ. Record varargs are reported at the component; constructors that would drop the component return `MigrationError::Unported`. |
| JPA `@Entity`, `@Table`, `@Id`, `@Column`, `@GeneratedValue(strategy = IDENTITY)`, local `@MappedSuperclass` | The Ultrafast ORM entity macro, named scalar columns, a single typed key, and inherited mapped fields. Associations and cascades require explicit ports. ORM repositories may read a scalar projection. Writes are stubbed when the projection omits associations or changes write semantics. Unsupported optimistic-lock metadata (including `@Version` on fields or accessors of a local mapped superclass) also disables repository writes without disabling supported reads. DDL is not generated. |
| `@RestController`, `@Controller` and Spring MVC mappings | Controller and routing macros for literal, simple paths (including named variables and path arrays), HTTP methods, and common literal request conditions. Scalar `@PathVariable`, `@RequestParam`, `@RequestHeader`, and `@CookieValue` bindings are emitted when compatible. A constant string response body can be translated; Java MVC views, binding models, validation and other handler behavior must be ported. Nonliteral or unsupported route conditions are **not** stripped to make a broader route. Controllers with unrecognized type annotations are withheld because composed annotations can change the route prefix, conditions, or activation. Superclasses and interfaces are inspected transitively; inherited annotations that may change routing or binding, and unresolved ancestry, withhold controller registration and method routes. A locally resolvable plain interface does not by itself disable routes. Inherited mappings are not merged or generated. |
| `@Service`, `@Component`, concrete `@Repository`, and constructor injection | Framework bean registration and `Arc` dependencies for local beans and generated repositories. The converter recognizes straight constructor assignments and Lombok final-field injection, not arbitrary constructor code. `@Value` on a field or constructor parameter supports scalar `${key}` and `${key:default}` placeholders. |
| `@Transactional` | The real transaction macro for translated methods, including common propagation, isolation, read-only, timeout and manager settings. On an unported method, the intended attribute is shown beside the stub but does not start a transaction; the stub must report the migration error even with no transaction manager. Unsupported settings, such as Java exception-class rollback rules, are reported. |
| Spring Data repository interfaces | Async traits backed by Ultrafast's ORM repository macro, basic CRUD, simple derived predicates and ordering, unsorted paging, and a subset of explicit native `SELECT` queries with named bindings. Derived pagination avoids collisions with ORM macro locals without changing named SQL bindings. JPQL and unsupported query methods or behavioral annotations remain typed errors rather than being interpreted as SQL. |
| Lombok `@Data`, `@Getter`, `@RequiredArgsConstructor` | Common accessors and setters, required-field construction/injection, and Rust derives where the field types permit. Lombok's Java hash and formatting contracts are not duplicated. |
| `application.properties`, `application.yml`, `application.yaml`, and `application-<profile>.*` | Byte-for-byte copies under `config/` with input-relative paths, e.g. `config/resources/application.properties` for a conventional `src/main/resources` file. Review secrets and backend URLs before sharing generated output. |

## Finish and verify the port

Start with `MIGRATION_TODO.md`: every item has the relative Java file and 1-based line plus the original snippet. The count is a count of migration items, not of Java files, lines, or methods. Unsupported methods return `MigrationError::Unported`, which identifies the source location without panicking. When the generated controller advice is registered, dispatched migration stubs return HTTP 501; the route's normal request conditions and any migrated argument binding still apply. Generated code doesn't claim Java behavior parity or extend the already hand-ported PetClinic application.

Wire the generated library into an application context. Set an explicit configuration directory (for example, `StandardEnvironment::builder().config_dir("config/resources")` for the layout above), register a `JdbcTemplate` for generated repositories, a transaction manager where needed, and the selected web/view infrastructure. Only configuration files are copied; templates, SQL scripts, assets, deployment and Java build/test files are not translated. Names are read from Java syntax tokens, so whitespace and comments around dots do not change identity; review items keep the original source spelling. Symbol resolution is source-only: it uses local declarations, explicit imports, and limited wildcard lookup, not Maven dependencies or a Java compiler. Ambiguous framework names are left for review rather than being used to infer MVC conditions or database mappings. The converter does not follow directory symlinks.

The CLI test suite migrates the pinned Java [Spring PetClinic revision `1a87d298`](https://github.com/spring-projects/spring-petclinic/tree/1a87d2987d2cb7bd4247859db286b068cad1c40c) and runs `cargo check` on the output with the local facade. A separate generated-project runtime test exercises injection, routes and typed errors without contacting a database. Neither check asserts that generated PetClinic runs as an application.
