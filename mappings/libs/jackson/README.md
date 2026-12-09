# Jackson mappings

`jackson3.toml` links the Jackson 3 ObjectMapper DTO path with the shared `com.fasterxml.jackson.annotation` contracts. Its [existing golden](../../../crates/ultrafast-jackson/tests/java/run.py) compares the original RealWorld DTOs with Jackson 3. The Jackson 2 tree reader uses its own `com.fasterxml.jackson.databind` classes and Jackson 2 exception hierarchy; Jackson 3 behavior is unchanged.

The Jackson 2 slice covers `new ObjectMapper().readTree(String)` with default settings, object/array lookup by key and index, `get` versus `path`, `size`, node-kind checks and typed value accessors. It preserves node identity, Java UTF-16 text, cached scalar node identities, and the distinction between missing and JSON null. Jackson 2 bean binding, configurable parser features, node serialization and other tree APIs are not linked. Full parser exception-message parity is not claimed.

```sh
export JAVA_HOME=/path/to/openjdk
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 mappings/libs/jackson/tests/run-jackson2.py
```

The test pins Jackson 2.20.0 and checks the same unmodified source on the JVM and as a native executable. Use `--jars <directory>` for offline execution with verified artifacts.
