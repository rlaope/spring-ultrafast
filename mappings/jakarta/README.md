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
