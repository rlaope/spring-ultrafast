# Spring and Jakarta mapping registry

Load this directory with `--mappings mappings/spring` and bind the trusted adapter package with `--adapter-crate ultrafast-spring-adapters=crates/ultrafast-context-support/java-adapters`. The adapter package is built only by translated applications that link these entries; it is not part of the native Rust workspace.

`core.toml` maps Spring Framework 7.0.11 `StringUtils` and its `hasText(String)` overload. Other overloads and methods remain unlinked. To compare the mapped call on the JVM and in a compiled Rust binary, run from the repository root:

```sh
cargo build --locked -p ultrafast-cli
python3 mappings/spring/tests/text_golden.py \
  "$HOME/.m2/repository/org/springframework/spring-core/7.0.11/spring-core-7.0.11.jar"
```

The golden requires a JDK (set `JAVA_HOME` as needed) and the real Spring Core jar. It compares standard output byte for byte. It does not claim translated MVC or application startup support.
