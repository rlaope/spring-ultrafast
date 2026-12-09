# Jakarta Java heap adapters

`persistence-enums.toml` links Jakarta Persistence 3.2.0 `CascadeType`,
`FetchType` and `GenerationType`. A constant has one identity per heap, with
Java's name and ordinal; each `values()` result is an independently mutable
array. This does not link persistence annotations or imply that their ORM
semantics are registered.

After building `ultrafast-cli`, run
`python3 crates/ultrafast-orm/tests/java/jpa_enums_golden.py` with the Jakarta
Persistence 3.2.0 jar in the Maven cache. The JVM and native runs use the same
Java probe and the native build uses the shipped registry without flags.

`persistence-embedded.toml` registers field-access `@Embedded` and nested
`@Embeddable` components with the repository plan. Each scalar leaf uses its
own physical column name, not a path-derived prefix. All-null components load
as null; `@Transient` fields stay off the SQL plan. Unsupported component
metadata and duplicate columns fail during Boot preflight. Run
`python3 crates/ultrafast-data-jpa/tests/embedded/run.py` for the H2 / Hibernate
HTTP comparison, including a dotted JPQL attribute and fresh-load behavior.

`persistence-listeners.toml` registers the sole `AuditingEntityListener`
shape, backed by the Spring Data auditing plan. See the Spring Data mappings
for its lifecycle and supported options.

`mvc-validation.toml` links `@NotNull` to live field validation of supported
Spring MVC form beans. `python3 mappings/jakarta/tests/validation/run.py`
compares omitted, empty and present input against Hibernate Validator.
The separate `--baseline --email` oracle reports the still-unlinked Email
constraint and provides its JVM behavior for a subsequent implementation.
